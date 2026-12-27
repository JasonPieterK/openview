package com.jasonpieterk.openview;

import android.app.Activity;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageInstaller;
import android.net.Uri;
import android.os.Build;
import android.provider.Settings;
import java.io.FileInputStream;
import java.io.InputStream;
import java.io.OutputStream;

/** Hands a checked APK to Android's installer; Android asks the person before it installs. */
public final class Updater extends BroadcastReceiver {
    private static final String ACTION = "com.jasonpieterk.openview.UPDATE";

    /** Empty when Android has taken over; otherwise what went wrong. */
    public static String install(Activity activity, String path) {
        try {
            // The first time, the person has to allow installs from this app.
            if (!activity.getPackageManager().canRequestPackageInstalls()) {
                activity.startActivity(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                        Uri.parse("package:" + activity.getPackageName())));
                return "Allow installs from OpenView, then press Update again.";
            }
            Context app = activity.getApplicationContext();
            IntentFilter filter = new IntentFilter(ACTION);
            if (Build.VERSION.SDK_INT >= 33) {
                app.registerReceiver(new Updater(), filter, Context.RECEIVER_NOT_EXPORTED);
            } else {
                app.registerReceiver(new Updater(), filter);
            }
            PackageInstaller installer = app.getPackageManager().getPackageInstaller();
            int id = installer.createSession(new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL));
            PackageInstaller.Session session = installer.openSession(id);
            try (InputStream in = new FileInputStream(path); OutputStream out = session.openWrite("apk", 0, -1)) {
                byte[] buffer = new byte[65536];
                for (int n; (n = in.read(buffer)) > 0; ) {
                    out.write(buffer, 0, n);
                }
                session.fsync(out);
            }
            int flags = PendingIntent.FLAG_UPDATE_CURRENT | (Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0);
            PendingIntent done = PendingIntent.getBroadcast(app, id, new Intent(ACTION).setPackage(app.getPackageName()), flags);
            session.commit(done.getIntentSender());
            session.close();
            return "";
        } catch (Exception e) {
            return String.valueOf(e.getMessage());
        }
    }

    @Override
    public void onReceive(Context context, Intent intent) {
        if (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, -1) == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            Intent ask = (Intent) intent.getParcelableExtra(Intent.EXTRA_INTENT);
            if (ask != null) {
                context.startActivity(ask.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            }
        }
    }
}
