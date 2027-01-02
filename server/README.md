# OpenView account server (cPanel)

Sign-in, two-step sign-in, mails, settings sync and the PC-to-phone relay. PHP 7.2 or newer with
`pdo_mysql`, `curl` and `openssl`, one MySQL database. No websockets, no cron.

1. cPanel > MySQL Databases: a new database and user for OpenView only. All privileges on that database only.
2. phpMyAdmin: import `schema.sql` into it.
3. File Manager: put everything in `api/` (`index.php`, `lib.php`, `words.php`, `.htaccess`) in a new folder `openview-api` in the site's public folder.
4. Copy `config.sample.php` to `openview-config.php` one level **above** the public folder, and fill it in.
5. Email Accounts: the `mail_from` mailbox must exist.
6. Open `<url>/auth/v1/settings`. It answers `{"external":...,"mfa":true}`.
7. The app uses `https://openview.360framed.com/openview-api`. For another server, build with
   `OPENVIEW_SERVER=<url>`.

## Update a server in use

1. Back up the database (phpMyAdmin, Export) and `openview-config.php`.
2. Upload `lib.php` and `words.php` first, then `index.php`. `openview-config.php` needs no change.
3. Open `<url>/auth/v1/settings` once. It answers `"accounts":2`. That first request adds five tables
   (`security`, `sessions`, `signins`, `tries`, `schema_info`) and encrypts stored authenticator secrets.
   No column is changed and no account is removed. To add the tables by hand, import `schema.sql` again.
4. The server makes `openview-key.php` beside `openview-config.php`, unless `secret` is set there. Back it
   up. Without it, authenticator and backup codes stop working.

Update the server before the app: a new app needs it, and an installed older app still signs in. An
older app must be updated to create an account or to switch on two-step sign-in. It can still change
the password within 15 minutes after signing in. Going back to the old `index.php` locks out accounts
with an authenticator, so restore the database backup with it.

## Rules

- New accounts: 18 or older and the terms. The birth date is judged and not stored.
- New passwords: 10 characters or more, not a common one. Older ones still sign in.
- Sign in with a password, a 6-digit code by mail (15 minutes), Google or GitHub. With an authenticator
  on, codes by mail are refused. Second step: authenticator, or an 8-digit code by mail; 10 backup codes.
- Wrong tries: 5 a mailed code; 10 passwords in 15 minutes for one address from one network; second
  step 8 a minute, 20 a day, 60 a week. Mails: 5 an hour for one address from one network, 20 from all
  new networks together. A network that has signed in before is not held up by strangers. After 20 wrong
  guesses in a day, codes to that address have 10 digits.
- Sessions end after 30 days unused and after 180 days.
- A change of address asks for a code from the old one and the password, and can be undone for 7 days.
- A deleted account goes after 30 days; signing in keeps it. There is no cron: it goes at the first
  account request after that.

Google and GitHub are optional: create the OAuth apps with the callback addresses written in
`config.sample.php`. The secrets stay in `openview-config.php` on the server.

Tested by `tests/account_server.rs` (PHP's built-in server, SQLite).
