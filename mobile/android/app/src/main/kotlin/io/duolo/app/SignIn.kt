package io.duolo.app

import io.duolo.app.core.AppError
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.LocalTextStyle
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch
import java.net.URI

/**
 * Signing in to a server (docs/design/mobile-sign-in.md): the first screen when the app's server wants it, and in the
 * pairing sheet for a computer on a server that does ([compact]: the server named, no logo or explanation). Google,
 * GitHub (in the browser) and an emailed code, as the server offers. [onSignedIn] once signed in to [server], whichever way.
 */
@Composable
fun SignInScreen(server: String, compact: Boolean = false, onSignedIn: () -> Unit = {}) {
    val model = LocalModel.current
    val t = model.t
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var email by rememberSaveable { mutableStateOf("") }
    var code by rememberSaveable { mutableStateOf("") }
    var codeSent by rememberSaveable { mutableStateOf(false) }
    var working by remember { mutableStateOf(false) }
    var failure by remember { mutableStateOf<AppError?>(null) }
    val codeFocus = remember { FocusRequester() }
    val methods = model.signInMethods(server)
    val busy = working || model.browserSigningIn
    val looksLikeEmail = email.trim().split("@").let { it.size == 2 && "." in it[1] }

    // Signed in here or in the browser (the link back comes to the activity).
    val signedIn = model.signIns[server] != null
    LaunchedEffect(signedIn) { if (signedIn) onSignedIn() }

    fun run(work: suspend () -> Unit) {
        working = true
        failure = null
        scope.launch {
            try {
                work()
            } catch (e: AppError) {
                failure = e
            }
            working = false
        }
    }

    fun sendCode() {
        if (!looksLikeEmail) return
        email = email.trim()
        run {
            model.sendCode(email, server)
            codeSent = true
            code = ""
        }
    }

    fun submitCode() = run { model.signIn(email, code, server) }

    fun browser(provider: String) {
        failure = null
        context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(model.startBrowserSignIn(provider, server))))
    }

    val outer = if (compact) Modifier.fillMaxWidth() else Modifier.fillMaxSize().background(palette.bg).statusBarsPadding().navigationBarsPadding()
        .imePadding().padding(horizontal = 24.dp)
    Column(outer.verticalScroll(rememberScrollState())) {
        if (compact) {
            Label(t("mobile.signIn.toConnect", "server" to URI(server).authority), Modifier.semantics { heading() }, size = 20.sp, weight = FontWeight.SemiBold)
            VSpace(20)
        } else {
            VSpace(56)
            Logo()
            VSpace(32)
            Label(t("mobile.signIn.title"), Modifier.semantics { heading() }, size = 28.sp, weight = FontWeight.SemiBold)
            VSpace(8)
            Label(t("mobile.signIn.body"), color = palette.muted)
            VSpace(32)
        }
        Column(Modifier.alpha(if (busy) 0.6f else 1f), Arrangement.spacedBy(8.dp)) {
            if ("google" in methods) BigButton(t("mobile.signIn.google"), primary = false, enabled = !busy) { browser("google") }
            if ("github" in methods) {
                Row(
                    Modifier.fillMaxWidth().defaultMinSize(minHeight = 50.dp).clip(RoundedCornerShape(25.dp)).background(palette.button)
                        .clickable(!busy, role = Role.Button) { browser("github") }.padding(horizontal = 16.dp, vertical = 12.dp),
                    Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
                    Alignment.CenterVertically,
                ) {
                    Icon(R.drawable.ic_mark_github, size = 16.dp)
                    Label(t("mobile.signIn.github"), weight = FontWeight.Medium)
                }
            }
            if ("email" in methods) {
                if (methods.size > 1) {
                    Label(t("mobile.signIn.or"), Modifier.fillMaxWidth().padding(vertical = 8.dp), size = 14.sp, color = palette.dim, align = TextAlign.Center)
                }
                if (codeSent) {
                    Label(t("mobile.signIn.codeSent", "email" to email), size = 14.sp, color = palette.muted)
                    LaunchedEffect(Unit) { codeFocus.requestFocus() }
                    Field(
                        code, t("mobile.signIn.code"), KeyboardType.NumberPassword, ImeAction.Done, Modifier.focusRequester(codeFocus),
                        onDone = { if (code.length == 6) submitCode() },
                    ) { next ->
                        code = next.filter(Char::isDigit).take(6)
                        if (code.length == 6 && !busy) submitCode()
                    }
                    BigButton(t("mobile.signIn.submit"), enabled = code.length == 6 && !busy) { submitCode() }
                    Row(Modifier.fillMaxWidth()) {
                        Label(
                            t("mobile.signIn.otherEmail"),
                            Modifier.weight(1f).clickable(role = Role.Button) {
                                codeSent = false
                                code = ""
                                failure = null
                            }.padding(vertical = 12.dp),
                            size = 14.sp, color = palette.greenText,
                        )
                        Label(
                            t("mobile.signIn.resend"), Modifier.clickable(!busy, role = Role.Button) { sendCode() }.padding(vertical = 12.dp),
                            size = 14.sp, color = palette.greenText,
                        )
                    }
                } else {
                    Field(email, t("mobile.signIn.email"), KeyboardType.Email, ImeAction.Send, onDone = ::sendCode) { email = it }
                    BigButton(t("mobile.signIn.sendCode"), enabled = looksLikeEmail && !busy) { sendCode() }
                }
            }
        }
        (failure ?: model.browserSignInFailure)?.let { Label(t.error(it.code), Modifier.padding(top = 12.dp), size = 14.sp, color = palette.bad) }
        if (!compact) {
            VSpace(32)
            PrivacyPolicyLink()
            Label(
                t("mobile.pair.privacy"), Modifier.fillMaxWidth().padding(vertical = 16.dp), size = 13.sp, color = palette.dim, align = TextAlign.Center,
            )
        }
    }
}

@Composable
private fun Field(
    value: String,
    placeholder: String,
    keyboard: KeyboardType,
    ime: ImeAction,
    modifier: Modifier = Modifier,
    onDone: () -> Unit,
    onChange: (String) -> Unit,
) = BasicTextField(
    value, onChange,
    modifier.fillMaxWidth().defaultMinSize(minHeight = 50.dp).clip(RoundedCornerShape(25.dp)).background(palette.raised)
        .border(1.dp, palette.line, RoundedCornerShape(25.dp)),
    textStyle = LocalTextStyle.current.copy(fontSize = 16.sp, color = palette.text),
    cursorBrush = SolidColor(palette.green),
    singleLine = true,
    keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = keyboard, imeAction = ime),
    keyboardActions = KeyboardActions { onDone() },
) { field ->
    Box(Modifier.padding(horizontal = 20.dp, vertical = 14.dp), Alignment.CenterStart) {
        if (value.isEmpty()) Label(placeholder, color = palette.muted)
        field()
    }
}
