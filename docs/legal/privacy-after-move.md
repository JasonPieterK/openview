# Privacy text for after accounts move to cPanel (not live)

Use only once the app is built with `OPENVIEW_SERVER` and the server is running.
In `site/privacy/index.html` change:

- "Accounts run on Supabase..." to: "Accounts run on our own server at REPLACE_ME_SERVER_HOST, rented from REPLACE_ME_HOSTING_COMPANY. It stores your email address, a hash of your password, your synced data and, if you turn on two-step sign-in, its secret."
- Remove "Supabase receives" and "Supabase sends": Google/GitHub details and mails go to and from that server.
- "When the app contacts Supabase" to the server host.
- "Supabase may store data outside your country" to the server's country: REPLACE_ME_SERVER_COUNTRY.
- State how long server logs and backups are kept: REPLACE_ME_RETENTION.
- Tell existing account holders about the move before moving their data.

Check each line against `server/api/index.php` before publishing.
