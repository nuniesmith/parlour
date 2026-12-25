import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import parlour.api.*

/** Whom this show or episode asks to pay, if anyone. */
internal val Show.payee get() = value?.takeIf { it.recipients.isNotEmpty() }?.let { Payee(id, title, it, guid = podcastGuid) }
internal val Episode.payee get() = value?.takeIf { it.recipients.isNotEmpty() }?.let { Payee(podcastId, showTitle, it, id, title) }

/** "12,500 sats" */
internal fun sats(amount: Long) = amount.toString().reversed().chunked(3).joinToString(",").reversed() + if (amount == 1L) " sat" else " sats"

/** More than this is taken for a slip of the finger. */
internal const val MOST_SATS = 1_000_000L

internal class BoostPage(val to: Payee) {
    var amount by mutableStateOf(to.value.suggestedSats?.toString() ?: "1000")
    var message by mutableStateOf("")
    var sender by mutableStateOf("")
    var sure by mutableStateOf(false)
    var address by mutableStateOf("")
    var rate by mutableStateOf<String?>(null)
    var limit by mutableStateOf<String?>(null)
    val sats get() = amount.toLongOrNull()?.takeIf { it in 1..MOST_SATS }
}

/** The feed's suggestion, which it writes in bitcoin, for each minute. An hour of it. */
private val ValueBlock.suggestedSats: Long? get() = suggested?.toDoubleOrNull()?.let { (it * 100_000_000 * 60).toLong() }?.takeIf { it in 100..10_000 }

@Composable
internal fun BoostButton(enabled: Boolean, open: () -> Unit) =
    OutlinedButton(open, Modifier.fillMaxWidth(), enabled = enabled) { Text("Boost this show") }

internal fun LazyListScope.boost(boosts: Boosts, page: BoostPage, openPayments: () -> Unit) {
    val to = page.to
    item(key = "to") { Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text("Boost ${to.showTitle}", style = MaterialTheme.typography.headlineSmall)
        to.episodeTitle?.let { Quiet(it) }
        Quiet("Send bitcoin to the people behind this show, from your own Lightning wallet.")
    } }
    boosts.problem?.let { why -> item(key = "problem") { Text(why, color = MaterialTheme.colorScheme.error) } }
    val sent = boosts.current?.takeIf { it.show == to.show && it.episode == to.episode }
    if (sent != null) {
        item(key = "sent") { Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(if (boosts.sending) "Sending ${sats(sent.sats)}" else sent.outcome, style = MaterialTheme.typography.titleMedium)
            if (boosts.sending) LinearProgressIndicator(Modifier.fillMaxWidth())
            else if (sent.open) Quiet("Your wallet didn't answer for some of it. That money may have gone, so look in your wallet before you send again.")
        } }
        items(sent.parts) { part -> Column {
            Row { Text(part.name, Modifier.weight(1f)); Text(sats(part.sats)) }
            Quiet(when (part.state) { Share.WAITING -> "Waiting"; Share.SENDING -> "Sending"; Share.PAID -> "Paid"; Share.UNCONFIRMED -> "No answer yet"
                Share.FAILED -> "Not paid. " + part.why.orEmpty() })
        } }
        if (!boosts.sending) item(key = "again") { OutlinedButton({ page.sure = false; boosts.again() }, Modifier.fillMaxWidth()) { Text("Send another") } }
    } else if (!boosts.connected) item(key = "connect") { Connect(boosts, page) }
    else if (!boosts.sending) item(key = "send") { Send(boosts, page) }
    if (boosts.connected) item(key = "stream") { Streaming(boosts, page) }
    item(key = "payments") { TextButton(openPayments) { Text("What you've sent") } }
    if (boosts.connected && !boosts.sending) item(key = "disconnect") { TextButton({ boosts.disconnect() }) { Text("Disconnect wallet") } }
}

private val Boost.outcome get() = when {
    count(Share.PAID) == parts.size -> "Sent ${sats(sats)}"
    paid > 0 -> "Sent ${sats(paid)} of ${sats(sats)}"
    open -> "Not sure yet"
    else -> "Nothing was sent"
}

@Composable
private fun Connect(boosts: Boosts, page: BoostPage) = Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
    Text("Connect your wallet", style = MaterialTheme.typography.titleMedium)
    Text("In your wallet app, make a Nostr Wallet Connect address for Parlour and give it a spending limit. Then paste it here.")
    OutlinedTextField(page.address, { page.address = it }, Modifier.fillMaxWidth(), label = { Text("Wallet address") }, singleLine = true,
        // It can spend money, so it isn't shown, or learned by the keyboard.
        visualTransformation = PasswordVisualTransformation(), keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, autoCorrectEnabled = false))
    Button({ boosts.startConnecting(page.address); page.address = "" }, Modifier.fillMaxWidth(), enabled = page.address.isNotBlank() && !boosts.connecting) {
        Text(if (boosts.connecting) "Connecting" else "Connect")
    }
    Quiet("It stays in this phone's secure storage, for this profile only. The Parlour server never gets it.")
}

@Composable
private fun Send(boosts: Boosts, page: BoostPage) = Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
    OutlinedTextField(page.amount, { page.amount = it.filter { c -> c in '0'..'9' }.take(7); page.sure = false }, Modifier.fillMaxWidth(), label = { Text("Sats") }, singleLine = true,
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number), isError = page.sats == null,
        supportingText = if (page.sats == null) ({ Text("From 1 to ${sats(MOST_SATS)}") }) else null)
    OutlinedTextField(page.message, { page.message = it.take(500) }, Modifier.fillMaxWidth(), label = { Text("Message (optional)") })
    OutlinedTextField(page.sender, { page.sender = it.take(60) }, Modifier.fillMaxWidth(), label = { Text("Your name (optional)") }, singleLine = true,
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done))
    Quiet("The show may read your message and name aloud. Some recipients can only take a short message, or none.")
    val parts = page.sats?.let { split(it, page.to.value.recipients) }.orEmpty()
    parts.forEach { (who, share) -> Row { Quiet(who.name ?: who.address.take(24)); Spacer(Modifier.weight(1f)); Quiet(sats(share)) } }
    if (page.sats != null && parts.isEmpty()) Text("This show names nobody to pay.", color = MaterialTheme.colorScheme.error)
    val focus = LocalFocusManager.current
    // The keyboard would cover the question.
    if (!page.sure) Button({ focus.clearFocus(); page.sure = true }, Modifier.fillMaxWidth(), enabled = parts.isNotEmpty()) { Text("Boost") }
    else {
        Text("Send ${sats(page.sats ?: 0)} now? It can't be taken back. Your wallet may add a network fee.")
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton({ page.sure = false }, Modifier.weight(1f)) { Text("Cancel") }
            Button({ page.sats?.let { boosts.start(page.to, it, page.message, page.sender) } }, Modifier.weight(1f), enabled = parts.isNotEmpty()) { Text("Send") }
        }
    }
}

@Composable
private fun Streaming(boosts: Boosts, page: BoostPage) = Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
    val now = boosts.stream
    Text("Sats while you listen", style = MaterialTheme.typography.titleMedium)
    val sentSoFar = "${sats(boosts.streamed)} sent this month, of at most ${sats(now.limit)}."
    if (page.to.show in now.shows) {
        Text("This show gets ${sats(now.rate)} for each minute you play. $sentSoFar")
        if (boosts.streamFull) Text("That is this month's limit, so nothing more is sent until next month.", color = MaterialTheme.colorScheme.error)
        boosts.streamProblem?.let { Text("Last time: $it", color = MaterialTheme.colorScheme.error) }
        OutlinedButton({ boosts.stopStream(page.to.show) }, Modifier.fillMaxWidth()) { Text("Stop") }
    } else {
        Quiet("Off for this show. When it is on, Parlour pays every $STREAM_MINUTES minutes you play, without asking. The amount and the limit are the same for every show.")
        val rate = (page.rate ?: now.rate.toString()); val limit = (page.limit ?: now.limit.toString())
        val a = rate.toLongOrNull()?.takeIf { it in 1..MOST_A_MINUTE }; val most = limit.toLongOrNull()?.takeIf { it in 1..MOST_SATS }
        val fits = a == null || most == null || most >= a * STREAM_MINUTES
        @Composable fun number(text: String, label: String, wrong: String?, change: (String) -> Unit) =
            OutlinedTextField(text, { change(it.filter { c -> c in '0'..'9' }.take(7)) }, Modifier.fillMaxWidth(), label = { Text(label) }, singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number), isError = wrong != null, supportingText = wrong?.let { { Text(it) } })
        number(rate, "Sats a minute", if (a == null) "From 1 to ${sats(MOST_A_MINUTE)}" else null) { page.rate = it }
        number(limit, "Most sats a month", if (most == null) "From 1 to ${sats(MOST_SATS)}" else if (!fits) "At least ${sats(a!! * STREAM_MINUTES)}, one payment" else null) { page.limit = it }
        if (a != null) Quiet("${sats(a * 60)} for an hour. $sentSoFar")
        boosts.streamProblem?.let { Text(it, color = MaterialTheme.colorScheme.error) }
        val focus = LocalFocusManager.current
        OutlinedButton({ focus.clearFocus(); boosts.startStream(page.to.show, a!!, most!!) }, Modifier.fillMaxWidth(), enabled = a != null && most != null && fits) { Text("Turn on for this show") }
    }
}

/** What this profile paid, from every phone. */
internal class PaymentsPage {
    var held by mutableStateOf<Payments?>(null)
    var more by mutableStateOf(false)

    suspend fun load(api: Phone) = add(api.payments(), emptyList())
    suspend fun older(api: Phone) { held?.let { add(api.payments(it.payments.lastOrNull()), it.payments) } }
    private fun add(found: Payments, before: List<Payment>) { more = found.payments.size >= 50; held = found.copy(payments = before + found.payments) }
}

internal fun LazyListScope.payments(api: Phone, page: PaymentsPage, enabled: Boolean, change: (suspend () -> Unit) -> Unit) {
    item(key = "sums") {
        var tries by remember { mutableStateOf(0) }
        var failed by remember { mutableStateOf(false) }
        LaunchedEffect(tries) {
            failed = false
            try { page.load(api) }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { failed = true }
        }
        if (failed) Row { Text("Could not load what you've sent.", Modifier.weight(1f)); TextButton({ tries++ }) { Text("Try again") } }
        page.held?.let { Text("${sats(it.monthSats)} this month · ${sats(it.totalSats)} in all") }
    }
    val rows = page.held?.payments ?: return
    if (rows.isEmpty()) item { Text("Nothing sent yet.") }
    items(rows, key = { it.id }) { row -> Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
        Row { Text(row.showTitle, Modifier.weight(1f)); Text(sats(row.sats)) }
        Quiet(listOfNotNull(row.sentAt.take(10), row.episodeTitle, "while listening".takeIf { row.action == "stream" }, row.failed.takeIf { it > 0 }?.let { "$it not paid" },
            row.unconfirmed.takeIf { it > 0 }?.let { "$it not confirmed" }).joinToString(" · "))
        row.message?.let { Text("“$it”", style = MaterialTheme.typography.bodyMedium) }
    } }
    if (page.more) item(key = "older") { OutlinedButton({ change { page.older(api) } }, Modifier.fillMaxWidth(), enabled = enabled) { Text("Older") } }
}
