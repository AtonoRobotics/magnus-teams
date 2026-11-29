# Admins set a one-time password for someone invited

Admin › People has a Set password button on each invited person's row. The admin types a password and passes it on themselves. The person signs in with it once, together with their email address or username. The app then asks them to choose their own password, and signs them in with that.

The server already had this (`/v1/admin/people/{id}/invite/password`, a temporary password that answers `must_choose` at sign-in), but nothing reached it. The app's sign-in also had no step for `must_choose`, so a one-time password led to a dead end. Both are added: the button, and the Choose your password step on the sign-in screen, through `/v1/password`.

Why only invited people: a one-time password never becomes the person's own. The admin never learns the password they use, and an active account's password is changed only by its holder (Settings, or "Forgot password?"). That is the server's existing rule, and it is kept.
