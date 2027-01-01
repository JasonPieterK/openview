package com.jasonpieterk.openview;

import android.app.Activity;
import android.credentials.Credential;
import android.credentials.CredentialManager;
import android.credentials.CredentialOption;
import android.credentials.GetCredentialException;
import android.credentials.GetCredentialRequest;
import android.credentials.GetCredentialResponse;
import android.os.Bundle;
import android.os.CancellationSignal;
import android.os.OutcomeReceiver;

/**
 * Asks Android's own account sheet for a Google ID token (Android 14 and up).
 * The names are those of Google's "googleid" library, which is not bundled.
 * Raw types on purpose: the bridge methods of the generic form crash d8 34 on JDK 21 output.
 */
@SuppressWarnings("unchecked")
public final class GoogleSignIn implements OutcomeReceiver {
    private static final String LIB = "com.google.android.libraries.identity.googleid.";
    private volatile String result;

    public static GoogleSignIn start(Activity activity, String clientId, String nonce) {
        Bundle ask = new Bundle();
        ask.putString(LIB + "BUNDLE_KEY_SERVER_CLIENT_ID", clientId);
        ask.putString(LIB + "BUNDLE_KEY_NONCE", nonce);
        ask.putBoolean(LIB + "BUNDLE_KEY_FILTER_BY_AUTHORIZED_ACCOUNTS", false);
        ask.putBoolean(LIB + "BUNDLE_KEY_AUTO_SELECT_ENABLED", false);
        ask.putBoolean(LIB + "BUNDLE_KEY_REQUEST_VERIFIED_PHONE_NUMBER", false);
        CredentialOption option = new CredentialOption.Builder(LIB + "TYPE_GOOGLE_ID_TOKEN_CREDENTIAL", ask, ask).build();
        GetCredentialRequest request = new GetCredentialRequest.Builder(new Bundle()).addCredentialOption(option).build();
        GoogleSignIn waiting = new GoogleSignIn();
        activity.getSystemService(CredentialManager.class)
                .getCredential(activity, request, new CancellationSignal(), activity.getMainExecutor(), waiting);
        return waiting;
    }

    /** Null while waiting; then "T" and the token, or "E" and what went wrong. */
    public String result() {
        return result;
    }

    @Override
    public void onResult(Object response) {
        Credential credential = ((GetCredentialResponse) response).getCredential();
        String token = credential.getData().getString(LIB + "BUNDLE_KEY_ID_TOKEN");
        result = token != null ? "T" + token : "Eno token in " + credential.getType();
    }

    @Override
    public void onError(Throwable thrown) {
        GetCredentialException error = (GetCredentialException) thrown;
        result = "E" + error.getType() + " " + error.getMessage();
    }
}
