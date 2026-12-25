# OpenView account server (cPanel)

Sign-in, two-step sign-in, password mails, settings sync and the PC-to-phone relay. PHP 7.2 or newer with
`pdo_mysql` and `curl`, one MySQL database. No websockets, no cron.

1. cPanel > MySQL Databases: a new database and user for OpenView only. All privileges on that database only.
2. phpMyAdmin: import `schema.sql` into it.
3. File Manager: put `api/index.php` and `api/.htaccess` in a new folder `openview-api` in the site's public folder.
4. Copy `config.sample.php` to `openview-config.php` one level **above** the public folder, and fill it in.
5. Email Accounts: the `mail_from` mailbox must exist.
6. Open `<url>/auth/v1/settings`. It answers `{"external":...,"mfa":true}`.
7. The app uses `https://openview.360framed.com/openview-api`. For another server, build with
   `OPENVIEW_SERVER=<url>`.

Google and GitHub are optional: create the OAuth apps with the callback addresses written in
`config.sample.php`. The secrets stay in `openview-config.php` on the server.

Tested by `tests/account_server.rs` (PHP's built-in server, SQLite). Live on cPanel (PHP 7.2, MySQL).
