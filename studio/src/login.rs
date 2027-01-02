//! The Enedi sign-in screen. Studio opens here until someone signs in, then
//! lands on News. The same form sits on the Account page when signed out.

use rune::{El, TextEdit, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Field, Kit, TextInput};

use crate::model::Studio;
use crate::platform::AuthStep;
use crate::shell;

pub fn screen(s: &Studio, _k: &Kit, window: (f32, f32)) -> Option<El> {
    if !s.platform.gated() {
        return None;
    }
    // The card is paper, like every page behind it. Only the room around it is dark.
    let paper = shell::paper_kit();
    let card = col()
        .key("login")
        .w(440.0)
        .padding(32.0)
        .gap(18.0)
        .radius(2.0)
        .fill(crate::paper::paper())
        .child(
            row()
                .gap(10.0)
                .items_center()
                .child(
                    rune::icon(&crate::icons::ENEDI, 34.0)
                        .color(crate::paper::ink())
                        .a11y_hidden(),
                )
                .child(
                    text("Enedi")
                        .font(shell::serif(&paper, 30.0))
                        .color(crate::paper::ink())
                        .selection_enabled(false),
                ),
        )
        .child(form(s, &paper));
    Some(
        el().key("login-screen")
            .absolute(0.0, 0.0)
            .w(window.0)
            .h(window.1)
            .fill(shell::color("#0c0a08"))
            .center()
            .child(card),
    )
}

/// Heading, fields, actions and the latest note for the current step.
pub fn form(s: &Studio, k: &Kit) -> El {
    let p = &s.platform;
    let email = p.email.text.trim().to_string();
    let (heading, lead, submit) = match p.step {
        AuthStep::SignIn => (
            "Sign in",
            "Sign in to play, keep your library and use the Shop.".to_string(),
            "Sign in",
        ),
        AuthStep::Create => (
            "Create your account",
            "Choose the name other players see.".to_string(),
            "Create account",
        ),
        AuthStep::Verify => (
            "Confirm your email",
            format!("Enter the 6-digit code we sent to {email}."),
            "Confirm email",
        ),
        AuthStep::Code => (
            "Sign in with a code",
            "We'll email you a one-time code. No password needed.".to_string(),
            "Email me a code",
        ),
        AuthStep::CodeSent => (
            "Enter your code",
            format!("Enter the 6-digit code we sent to {email}."),
            "Sign in",
        ),
        AuthStep::Forgot => (
            "Reset your password",
            "We'll email you a code to choose a new password.".to_string(),
            "Send reset code",
        ),
        AuthStep::Reset => (
            "Choose a new password",
            format!("Enter the code we sent to {email} and a new password."),
            "Save password",
        ),
    };
    let mut column = col()
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .key("login-form")
        .child(shell::stack_title(k, heading).key("login-heading"))
        .child(shell::prose(k, &lead));

    match p.step {
        AuthStep::SignIn => {
            column = column
                .child(input(
                    k,
                    "Email",
                    "you@example.com",
                    &p.email,
                    false,
                    true,
                    |s| &mut s.platform.email,
                ))
                .child(input(
                    k,
                    "Password",
                    "Your password",
                    &p.password,
                    true,
                    false,
                    |s| &mut s.platform.password,
                ));
        }
        AuthStep::Create => {
            column = column
                .child(input(
                    k,
                    "Name",
                    "How you appear on Enedi",
                    &p.name,
                    false,
                    true,
                    |s| &mut s.platform.name,
                ))
                .child(input(
                    k,
                    "Email",
                    "you@example.com",
                    &p.email,
                    false,
                    false,
                    |s| &mut s.platform.email,
                ))
                .child(input(
                    k,
                    "Password",
                    "At least 8 characters",
                    &p.password,
                    true,
                    false,
                    |s| &mut s.platform.password,
                ));
        }
        AuthStep::Code | AuthStep::Forgot => {
            column = column.child(input(
                k,
                "Email",
                "you@example.com",
                &p.email,
                false,
                true,
                |s| &mut s.platform.email,
            ));
        }
        AuthStep::Verify | AuthStep::CodeSent => {
            column = column.child(input(k, "Code", "6 digits", &p.code, false, true, |s| {
                &mut s.platform.code
            }));
        }
        AuthStep::Reset => {
            column = column
                .child(input(k, "Code", "6 digits", &p.code, false, true, |s| {
                    &mut s.platform.code
                }))
                .child(input(
                    k,
                    "New password",
                    "At least 8 characters",
                    &p.password,
                    true,
                    false,
                    |s| &mut s.platform.password,
                ));
        }
    }

    column = column.child(
        Button::new(if p.signing { "Working…" } else { submit })
            .variant(ButtonVariant::Submit)
            .disabled(p.signing)
            .on_press(|s: &mut Studio| s.platform_sign_in())
            .build(k)
            .w_full()
            .key("enedi-sign-in"),
    );

    if !p.account_note.is_empty() {
        column = column.child(
            text(p.account_note.clone())
                .font(k.ty.small)
                .color(shell::status_color(k, &p.account_note))
                .wrap()
                .w_full()
                .min_w(0.0)
                .key("enedi-account-note"),
        );
    }

    let links: Vec<El> = match p.step {
        AuthStep::SignIn => vec![
            link(k, "Forgot password?", "login-forgot", |s| {
                s.set_auth_step(AuthStep::Forgot)
            }),
            link(k, "Email me a sign-in code", "login-code", |s| {
                s.set_auth_step(AuthStep::Code)
            }),
        ],
        AuthStep::Verify | AuthStep::CodeSent | AuthStep::Reset => vec![
            link(k, "Send a new code", "login-resend", |s| s.resend_code()),
            link(k, "Back to sign in", "login-back", |s| {
                s.set_auth_step(AuthStep::SignIn)
            }),
        ],
        _ => vec![link(k, "Back to sign in", "login-back", |s| {
            s.set_auth_step(AuthStep::SignIn)
        })],
    };
    column = column.child(row().w_full().gap(4.0).items_center().children(links));

    if matches!(p.step, AuthStep::SignIn | AuthStep::Create) {
        let google = crate::google::configured();
        column = column
            .child(el().w_full().h(1.0).fill(shell::line(k)).a11y_hidden())
            .child(
                Button::new("Continue with Google")
                    .variant(ButtonVariant::Outline)
                    .disabled(p.signing || !google)
                    .help(if google {
                        "Sign in with your Google account in the browser"
                    } else {
                        crate::google::unavailable()
                    })
                    .on_press(|s: &mut Studio| s.google_sign_in())
                    .build(k)
                    .w_full()
                    .key("login-google"),
            )
            .child(
                row()
                    .w_full()
                    .gap(6.0)
                    .items_center()
                    .child(
                        text(if p.step == AuthStep::SignIn {
                            "New to Enedi?"
                        } else {
                            "Already have an account?"
                        })
                        .font(k.ty.body)
                        .color(shell::quiet(k)),
                    )
                    .child(if p.step == AuthStep::SignIn {
                        link(k, "Create an account", "login-create", |s| {
                            s.set_auth_step(AuthStep::Create)
                        })
                    } else {
                        link(k, "Sign in", "login-signin", |s| {
                            s.set_auth_step(AuthStep::SignIn)
                        })
                    }),
            );
    }
    column
}

fn link(k: &Kit, label: &str, key: &str, on: impl Fn(&mut Studio) + 'static) -> El {
    Button::new(label.to_owned())
        .variant(ButtonVariant::Ghost)
        .on_press(on)
        .build(k)
        .key(key.to_string())
}

fn input(
    k: &Kit,
    label: &str,
    placeholder: &str,
    edit: &TextEdit,
    secure: bool,
    focus: bool,
    on_edit: impl Fn(&mut Studio) -> &mut TextEdit + 'static,
) -> El {
    let mut field = TextInput::new(edit)
        .label(label)
        .placeholder(placeholder)
        .spellcheck(false)
        .width(None)
        .on_edit(on_edit)
        .on_change(|_: &mut Studio, _| {})
        .on_submit(|s: &mut Studio, _| s.platform_sign_in());
    if secure {
        field = field.secure();
    }
    let mut control = field.build(k).w_full().min_w(0.0);
    if focus {
        control = control.autofocus();
    }
    Field::new().label(label).control(control).build(k)
}
