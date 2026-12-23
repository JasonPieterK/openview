# Error codes

Every message reads: what happened, `Fix:` what to do, then a code. They are also written to `error.log` next to the settings (`%APPDATA%\OpenView` on Windows), and agents receive them in the same form.

| Code | What happened | What to do |
| --- | --- | --- |
| OV-101 | Binance cannot be reached. | Check the internet connection. OpenView retries by itself; if your network blocks Binance, use another network. |
| OV-102 | Past candles could not be loaded. | Check the symbol name. OpenView retries in 5 seconds. |
| OV-201 | MetaTrader 5 is not sending prices. | Install MetaTrader 5, open it and log in once. OpenView connects by itself. |
| OV-202 | The order was not done. | Read the reason, then check MetaTrader 5 before trying again. |
| OV-301 | You are not signed in. | Open Account and sign in. |
| OV-302 | Sign-in did not work. | Check the email and password. A new account must first confirm the link sent by email. |
| OV-303 | The account server cannot be reached. | Check the internet connection. OpenView reconnects by itself. |
| OV-304 | Your PC is not sending gold and forex. | On the PC keep OpenView open, sign in to the same account, switch on Send prices to my phone, and start MetaTrader 5. |
| OV-401 | Agent control is off. | In OpenView press Agent at the bottom and switch control on. |
| OV-402 | OpenView is not running. | Open OpenView on this computer, then try again. |
| OV-403 | The agent asked for something OpenView cannot do. | Read the detail, correct the tool arguments and call again. |
| OV-501 | Settings could not be saved. | Free some disk space and check that the OpenView folder in AppData is writable. |
| OV-502 | The graphics driver could not start. | Update the graphics driver, or set OPENVIEW_RENDERER=gl and start again. |
| OV-503 | OpenView stopped unexpectedly. | Start it again. If it repeats, send error.log with a short note of what you did. |
