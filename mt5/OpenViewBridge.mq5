//+------------------------------------------------------------------+
//| OpenView bridge: writes prices to the common Files folder.        |
//| Read only. It never places, changes or closes orders.             |
//+------------------------------------------------------------------+
#property copyright "MIT License"
#property version   "1.00"
#property description "Sends Market Watch prices and candles to the OpenView app."

#define DIR "OpenView\\"
#define BARS 1000

int ticks = 0;

int OnInit()
  {
   FolderCreate("OpenView", FILE_COMMON);
   WriteSymbols();
   EventSetTimer(1);
   return(INIT_SUCCEEDED);
  }

void OnDeinit(const int reason) { EventKillTimer(); }
void OnTick() {}

// Write to a temp file, then swap it in, so the app never reads half a file.
void Put(const string name, const string text)
  {
   int h = FileOpen(DIR + name + ".tmp", FILE_WRITE | FILE_TXT | FILE_ANSI | FILE_COMMON, 0, CP_UTF8);
   if(h == INVALID_HANDLE)
      return;
   FileWriteString(h, text);
   FileClose(h);
   FileMove(DIR + name + ".tmp", FILE_COMMON, DIR + name, FILE_COMMON | FILE_REWRITE);
  }

void WriteSymbols()
  {
   string out = "";
   int total = SymbolsTotal(false);
   for(int i = 0; i < total; i++)
      out += SymbolName(i, false) + "\n";
   Put("symbols.csv", out);
  }

string Safe(string s)
  {
   for(int i = 0; i < StringLen(s); i++)
     {
      ushort c = StringGetCharacter(s, i);
      bool ok = (c >= '0' && c <= '9') || (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || c == '.' || c == '-';
      if(!ok)
         StringSetCharacter(s, i, '_');
     }
   return s;
  }

ENUM_TIMEFRAMES Frame(const int seconds)
  {
   switch(seconds)
     {
      case 60:      return PERIOD_M1;
      case 180:     return PERIOD_M3;
      case 300:     return PERIOD_M5;
      case 900:     return PERIOD_M15;
      case 1800:    return PERIOD_M30;
      case 3600:    return PERIOD_H1;
      case 7200:    return PERIOD_H2;
      case 14400:   return PERIOD_H4;
      case 21600:   return PERIOD_H6;
      case 43200:   return PERIOD_H12;
      case 86400:   return PERIOD_D1;
      case 604800:  return PERIOD_W1;
      case 2592000: return PERIOD_MN1;
     }
   return PERIOD_M1;
  }

// Broker server time minus UTC, rounded to half hours.
long Offset()
  {
   return (long)MathRound((double)(TimeTradeServer() - TimeGMT()) / 1800.0) * 1800;
  }

void WriteBars(const string symbol, const int seconds, const long offset)
  {
   MqlRates r[];
   int n = CopyRates(symbol, Frame(seconds), 0, BARS, r);
   if(n <= 0)
      return;
   int digits = (int)SymbolInfoInteger(symbol, SYMBOL_DIGITS);
   string out = "";
   for(int i = 0; i < n; i++)
      out += IntegerToString((long)r[i].time - offset) + "," + DoubleToString(r[i].open, digits) + "," +
             DoubleToString(r[i].high, digits) + "," + DoubleToString(r[i].low, digits) + "," +
             DoubleToString(r[i].close, digits) + "," + IntegerToString(r[i].tick_volume) + "\n";
   Put("bars_" + Safe(symbol) + "_" + IntegerToString(seconds) + ".csv", out);
  }

void OnTimer()
  {
   Put("status.csv", IntegerToString((long)TimeGMT()) + "\n");
   if(++ticks % 60 == 0)
      WriteSymbols();
   int h = FileOpen(DIR + "request.csv", FILE_READ | FILE_TXT | FILE_ANSI | FILE_COMMON, 0, CP_UTF8);
   if(h == INVALID_HANDLE)
      return;
   string quotes = "";
   long offset = Offset();
   while(!FileIsEnding(h))
     {
      string line = FileReadString(h);
      int comma = StringFind(line, ",");
      if(comma <= 0)
         continue;
      string symbol = StringSubstr(line, 0, comma);
      int seconds = (int)StringToInteger(StringSubstr(line, comma + 1));
      if(!SymbolSelect(symbol, true))
         continue;
      if(seconds > 0)
         WriteBars(symbol, seconds, offset);
      else
        {
         int digits = (int)SymbolInfoInteger(symbol, SYMBOL_DIGITS);
         quotes += symbol + "," + DoubleToString(SymbolInfoDouble(symbol, SYMBOL_BID), digits) + "," +
                   DoubleToString(iOpen(symbol, PERIOD_D1, 0), digits) + "," +
                   DoubleToString(SymbolInfoDouble(symbol, SYMBOL_ASK), digits) + "\n";
        }
     }
   FileClose(h);
   Put("quotes.csv", quotes);
  }
