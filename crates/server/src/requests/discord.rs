//! Discord users are explicitly linked to profiles, never to admin sessions.
use super::*;
use parlour_discord::{Command, Kind};
use std::{collections::HashMap, env};

pub fn spawn(state: AppState) {
    let Ok(token) = env::var("PARLOUR_DISCORD_TOKEN") else {
        return;
    };
    let guild = env::var("PARLOUR_DISCORD_GUILD")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|id| *id != 0);
    let links = env::var("PARLOUR_DISCORD_PROFILES")
        .ok()
        .and_then(|v| serde_json::from_str::<HashMap<u64, Uuid>>(&v).ok())
        .filter(|m| !m.is_empty());
    let (Some(guild), Some(links)) = (guild, links) else {
        tracing::error!("Discord disabled: check guild ID and profile mappings");
        return;
    };
    tokio::spawn(async move {
        let result = parlour_discord::run(token, guild, move |author, cmd| {
            let profile = links.get(&author).copied();
            let state = state.clone();
            async move { reply(&state, profile, cmd).await }
        })
        .await;
        if result.is_err() {
            tracing::error!("Discord bot stopped. Check the token and guild permissions.");
        }
    });
}

async fn reply(s: &AppState, profile: Option<Uuid>, cmd: Command) -> String {
    let Some(profile) = profile else {
        return "Ask the server owner to link your Discord ID to a profile.".into();
    };
    match execute(s, profile, cmd).await {
        Ok(text) => text,
        Err(
            AppError::Conflict(msg)
            | AppError::BadRequest(msg)
            | AppError::NotFound(msg)
            | AppError::Unavailable(msg),
        ) => msg,
        Err(_) => "Parlour couldn't complete the command. Check Requests before retrying.".into(),
    }
}

async fn execute(s: &AppState, profile: Uuid, cmd: Command) -> Result<String, AppError> {
    let user_id=sqlx::query_scalar("SELECT p.user_id FROM profiles p JOIN users u ON p.user_id=u.id WHERE p.id=$1 AND p.pin_hash IS NULL AND u.disabled_at IS NULL")
        .bind(profile).fetch_optional(&s.pool).await?.ok_or_else(||AppError::NotFound("This profile is unavailable for Discord.".into()))?;
    let user = Requester { user_id, profile };
    let lines: Vec<String> = match cmd {
        Command::Library(title)=>{
            let title=title.trim();
            if !(2..=200).contains(&title.len()){return Ok("Enter at least two characters of a title.".into())}
            sqlx::query_scalar("SELECT concat(i.title, ' · ', i.kind, CASE WHEN i.year IS NOT NULL THEN ' · '||i.year END)
                FROM media_items i JOIN library_access a ON a.library_id=i.library_id
                WHERE a.profile_id=$1 AND parlour_rating_allows(a.max_rating,i.id) AND i.available
                AND i.parent_id IS NULL AND strpos(lower(i.title),lower($2))>0 ORDER BY i.sort_title LIMIT 15")
                .bind(profile).bind(title).fetch_all(&s.pool).await?
        }
        Command::Downloads|Command::Queue=>{
            sqlx::query_scalar("SELECT concat(title, CASE WHEN season>0 THEN ' · Season '||season END,
                ' · ',status, CASE WHEN queue_id IS NOT NULL THEN ' · Needs administrator attention' END)
                FROM media_requests WHERE profile_id=$1 AND status NOT IN ('declined','available')
                AND (NOT $2 OR status='processing') ORDER BY created_at DESC,season LIMIT 20")
                .bind(profile).bind(matches!(cmd,Command::Downloads)).fetch_all(&s.pool).await?
        }
        Command::Request(kind,title,seasons)=>return request(s,user,kind,title,seasons).await,
    };
    Ok(if lines.is_empty() {
        "No matching items.".into()
    } else {
        lines.join("\n")
    })
}

async fn request(
    s: &AppState,
    user: Requester,
    kind: Kind,
    title: String,
    seasons: Option<String>,
) -> Result<String, AppError> {
    let title = title.trim();
    if title.is_empty() || title.len() > 200 || (seasons.is_some() && !matches!(kind, Kind::Series))
    {
        return Err(invalid());
    }
    let kind = match kind {
        Kind::Movie => "movie",
        Kind::Series => "series",
        Kind::Ebook | Kind::Audiobook => {
            let kind = if matches!(kind, Kind::Ebook) {
                "ebooks"
            } else {
                "audiobooks"
            };
            books::submit(
                s,
                user,
                books::Book {
                    kind: kind.into(),
                    title: title.into(),
                },
            )
            .await?;
            return Ok("Book submitted for administrator review.".into());
        }
    };
    if let Some(id) = title.strip_prefix("tmdb:") {
        let tmdb_id = id.parse().map_err(|_| invalid())?;
        let seasons = match seasons {
            Some(list) => list
                .split(',')
                .map(|n| n.trim().parse::<i32>().map_err(|_| invalid()))
                .collect::<Result<Vec<_>, _>>()?,
            None if kind == "series" => return Ok("Specify seasons, for example 1,3.".into()),
            None => vec![],
        };
        submit(
            s,
            user,
            Intake {
                kind: kind.into(),
                tmdb_id,
                seasons,
            },
        )
        .await?;
        return Ok("Request submitted. Use /queue to check its status.".into());
    }
    let (media, client) = access(s, user.profile, kind).await?;
    let results = client
        .search(media, title, None)
        .await
        .map_err(|_| provider())?;
    if results.is_empty() {
        return Ok("No matching titles.".into());
    }
    let mut lines=vec!["Run /request again with the same format and a tmdb:ID as the title. Include seasons for a series.".into()];
    for item in results.into_iter().take(8) {
        let year = item.year.map(|y| format!(" ({y})")).unwrap_or_default();
        lines.push(format!("tmdb:{} · {}{year}", item.provider_id, item.title));
    }
    Ok(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "needs a fresh PARLOUR_TEST_DATABASE_URL"]
    async fn discord_profile_flow() {
        let pool = parlour_db::connect(&env::var("PARLOUR_TEST_DATABASE_URL").unwrap())
            .await
            .unwrap();
        parlour_db::migrate(&pool).await.unwrap();
        let s = AppState::new(pool.clone(), None, false);
        let uid:Uuid=sqlx::query_scalar("INSERT INTO users(username,password_hash,is_admin) VALUES('reader','unused',true) RETURNING id").fetch_one(&pool).await.unwrap();
        let profiles: Vec<Uuid> = sqlx::query_scalar(
            "INSERT INTO profiles(user_id,name) VALUES($1,'One'),($1,'Two') RETURNING id",
        )
        .bind(uid)
        .fetch_all(&pool)
        .await
        .unwrap();
        let p = Some(profiles[0]);
        let book = || Command::Request(Kind::Ebook, "The Odyssey".into(), None);
        assert!(reply(&s, None, book()).await.contains("link"));
        assert!(reply(&s, p, book()).await.contains("No unrestricted"));
        sqlx::query(
            "WITH l AS (INSERT INTO libraries(name,kind) VALUES('Reading','ebooks') RETURNING id),
            paths AS (INSERT INTO library_paths(library_id,path) SELECT id,'/reading' FROM l)
            INSERT INTO library_access(profile_id,library_id) SELECT $1,id FROM l",
        )
        .bind(profiles[0])
        .execute(&pool)
        .await
        .unwrap();
        assert!(reply(&s, p, book()).await.contains("submitted"));
        assert!(reply(&s, p, book()).await.contains("Already requested"));
        assert_eq!(reply(&s, p, Command::Queue).await, "The Odyssey · pending");
        assert_eq!(
            reply(&s, Some(profiles[1]), Command::Queue).await,
            "No matching items."
        );
        assert_eq!(reply(&s, p, Command::Downloads).await, "No matching items.");
        sqlx::query("INSERT INTO media_requests(user_id,profile_id,title,tmdb_id,season,status,queue_id,reason)
            VALUES ($1,$2,'Example',12,0,'processing',55,'Private server path')")
            .bind(uid).bind(profiles[0]).execute(&pool).await.unwrap();
        assert_eq!(
            reply(&s, p, Command::Downloads).await,
            "Example · processing · Needs administrator attention"
        );
        sqlx::query(
            "WITH l AS (INSERT INTO libraries(name,kind) VALUES('Films','movies') RETURNING id),
            grant_access AS (INSERT INTO library_access(profile_id,library_id) SELECT $1,id FROM l)
            INSERT INTO media_items(library_id,kind,stable_key,title,sort_title,year)
            SELECT id,'movie','fixture','Odyssey','odyssey',2020 FROM l",
        )
        .bind(profiles[0])
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(
            reply(&s, p, Command::Library("odyssey".into())).await,
            "Odyssey · movie · 2020"
        );
        assert_eq!(
            reply(&s, Some(profiles[1]), Command::Library("Odyssey".into())).await,
            "No matching items."
        );
        sqlx::query("UPDATE profiles SET pin_hash='locked' WHERE id=$1")
            .bind(profiles[1])
            .execute(&pool)
            .await
            .unwrap();
        assert!(reply(&s, Some(profiles[1]), Command::Queue)
            .await
            .contains("unavailable"));
        sqlx::query("UPDATE users SET disabled_at=now() WHERE id=$1")
            .bind(uid)
            .execute(&pool)
            .await
            .unwrap();
        assert!(reply(&s, p, Command::Queue).await.contains("unavailable"));
    }
}
