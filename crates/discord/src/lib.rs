//! Guild-only slash commands. The server owns profile authorization and request policy.
#![cfg(feature = "bot")]

use poise::serenity_prelude as serenity;
use std::{future::Future, pin::Pin};

#[derive(poise::ChoiceParameter, Debug)]
pub enum Kind {
    Movie,
    Series,
    Ebook,
    Audiobook,
}

pub enum Command {
    Request(Kind, String, Option<String>),
    Library(String),
    Downloads,
    Queue,
}

type Error = Box<dyn std::error::Error + Send + Sync>;
type Context<'a> = poise::Context<'a, Bot, Error>;
type Reply = Pin<Box<dyn Future<Output = String> + Send>>;
struct Bot {
    guild: serenity::GuildId,
    execute: Box<dyn Fn(u64, Command) -> Reply + Send + Sync>,
}

async fn respond(ctx: Context<'_>, command: Command) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    let text = if ctx.guild_id() == Some(ctx.data().guild) {
        (ctx.data().execute)(ctx.author().id.get(), command).await
    } else {
        "This server isn't linked to Parlour.".into()
    };
    let mut content = String::new();
    for c in text.chars() {
        if content.len() + c.len_utf8() > 1950 {
            content.push('…');
            break;
        }
        content.push(c);
    }
    ctx.send(
        poise::CreateReply::default()
            .ephemeral(true)
            .content(content)
            .allowed_mentions(serenity::CreateAllowedMentions::new()),
    )
    .await?;
    Ok(())
}

/// Search by title, submit a movie or show with tmdb:ID, or request a book by title and author.
#[poise::command(slash_command, guild_only)]
async fn request(
    ctx: Context<'_>,
    #[description = "Media format"] kind: Kind,
    #[description = "Title to search, tmdb:ID to submit, or book title and author"] title: String,
    #[description = "Required for series submissions, for example 1,3"] seasons: Option<String>,
) -> Result<(), Error> {
    respond(ctx, Command::Request(kind, title, seasons)).await
}

/// Search available titles in your Parlour libraries.
#[poise::command(slash_command, guild_only)]
async fn library(
    ctx: Context<'_>,
    #[description = "Title to find"] title: String,
) -> Result<(), Error> {
    respond(ctx, Command::Library(title)).await
}

/// Show your processing downloads and any warnings.
#[poise::command(slash_command, guild_only)]
async fn downloads(ctx: Context<'_>) -> Result<(), Error> {
    respond(ctx, Command::Downloads).await
}

/// Show your outstanding requests.
#[poise::command(slash_command, guild_only)]
async fn queue(ctx: Context<'_>) -> Result<(), Error> {
    respond(ctx, Command::Queue).await
}

pub async fn run<F, Fut>(token: String, guild: u64, execute: F) -> Result<(), Error>
where
    F: Fn(u64, Command) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = String> + Send + 'static,
{
    let guild = serenity::GuildId::new(guild);
    let framework = poise::Framework::builder()
        .options(poise::FrameworkOptions {
            commands: vec![request(), library(), downloads(), queue()],
            on_error: |_| {
                Box::pin(async {
                    eprintln!("Discord command or registration failed");
                })
            },
            ..Default::default()
        })
        .setup(move |ctx, _, framework| {
            Box::pin(async move {
                poise::builtins::register_in_guild(ctx, &framework.options().commands, guild)
                    .await?;
                Ok(Bot {
                    guild,
                    execute: Box::new(move |user, cmd| Box::pin(execute(user, cmd))),
                })
            })
        })
        .build();
    let mut client = serenity::ClientBuilder::new(token, serenity::GatewayIntents::GUILDS)
        .framework(framework)
        .await?;
    client.start().await?;
    Ok(())
}
