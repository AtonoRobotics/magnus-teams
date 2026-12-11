//! Sending the server's account email: password recovery, invitations.
//! One SMTP server from `[mail]`, credentials in the vault; the message is
//! plain text. Answers whether the email went out: with no `[mail]`, sent
//! nowhere, so the caller can say so (an admin-relayed link instead of a
//! claim).

use anyhow::{Context, Result};
use lettre::message::header::{ContentType, InReplyTo, References};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

fn build_transport_from(m: &crate::mail_config::Mail, secret: Option<&str>) -> Result<(lettre::message::Mailbox, AsyncSmtpTransport<Tokio1Executor>)> {
    let creds: Option<Credentials> = match (&m.username, secret) {
        (Some(user), Some(pw)) => Some(Credentials::new(user.clone(), pw.to_string())),
        (None, None) => None,
        _ => anyhow::bail!("mail.username and mail.credential are set together, or neither"),
    };
    let from: lettre::message::Mailbox = m.from.parse().with_context(|| format!("mail.from {} does not parse", m.from))?;
    let transport = match m.tls.as_str() {
        "tls" => {
            let b = AsyncSmtpTransport::<Tokio1Executor>::relay(&m.host)?.port(m.port);
            match creds {
                Some(c) => b.credentials(c).build(),
                None => b.build(),
            }
        }
        "none" => {
            let b = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&m.host).port(m.port);
            match creds {
                Some(c) => b.credentials(c).build(),
                None => b.build(),
            }
        }
        _ => {
            let b = AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&m.host)?.port(m.port);
            match creds {
                Some(c) => b.credentials(c).build(),
                None => b.build(),
            }
        }
    };
    Ok((from, transport))
}

pub(crate) fn mail_secret(k: &crate::kernel::Kernel) -> Result<Option<String>> {
    let Some(m) = &k.cfg.mail else { return Ok(None) };
    match (&m.username, &m.credential) {
        (Some(_), Some(credential)) => {
            let secret = k.vault.get(credential)?.ok_or_else(|| anyhow::anyhow!("the vault holds no secret named {credential}"))?;
            Ok(Some(secret.expose().to_string()))
        }
        (None, None) => Ok(None),
        _ => anyhow::bail!("mail.username and mail.credential are set together, or neither"),
    }
}

pub async fn send(k: &crate::kernel::Kernel, to: &str, subject: &str, text: String) -> Result<bool> {
    send_reply(k, to, subject, None, text).await
}

pub async fn send_reply(k: &crate::kernel::Kernel, to: &str, subject: &str, in_reply_to: Option<&str>, text: String) -> Result<bool> {
    let Some(m) = &k.cfg.mail else { return Ok(false) };
    let secret = mail_secret(k)?;
    send_with_secret(m, secret.as_deref(), to, subject, in_reply_to, text).await?;
    Ok(true)
}

pub(crate) async fn send_with_secret(m: &crate::mail_config::Mail, secret: Option<&str>, to: &str, subject: &str, in_reply_to: Option<&str>, text: String) -> Result<()> {
    let (from, transport) = build_transport_from(m, secret)?;
    let to_box: lettre::message::Mailbox = to.parse().with_context(|| format!("{to} does not parse as an address"))?;
    let mut builder = Message::builder().from(from).to(to_box).subject(subject);
    if let Some(reply_id) = in_reply_to.map(str::trim).filter(|s| !s.is_empty()) {
        builder = builder.header(InReplyTo::from(reply_id.to_string())).header(References::from(reply_id.to_string()));
    }
    let msg = builder.header(ContentType::TEXT_PLAIN).body(text)?;
    AsyncTransport::send(&transport, msg).await?;
    Ok(())
}
