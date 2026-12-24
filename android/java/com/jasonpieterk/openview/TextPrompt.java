package com.jasonpieterk.openview;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.DialogInterface;
import android.text.InputType;
import android.view.WindowManager;
import android.widget.EditText;

/** The system's own text box, for the fields the app draws itself. */
public final class TextPrompt implements Runnable, DialogInterface.OnClickListener, DialogInterface.OnDismissListener {
    private final Activity activity;
    private final String initial;
    private final boolean password;
    private EditText field;
    private volatile String result;

    private TextPrompt(Activity activity, String initial, boolean password) {
        this.activity = activity;
        this.initial = initial;
        this.password = password;
    }

    public static TextPrompt start(Activity activity, String initial, boolean password) {
        TextPrompt prompt = new TextPrompt(activity, initial, password);
        activity.runOnUiThread(prompt);
        return prompt;
    }

    /** Null while waiting; then "T" and the text, or "E" for Cancel. */
    public String result() {
        return result;
    }

    @Override
    public void run() {
        field = new EditText(activity);
        field.setInputType(InputType.TYPE_CLASS_TEXT
                | (password ? InputType.TYPE_TEXT_VARIATION_PASSWORD : InputType.TYPE_TEXT_FLAG_MULTI_LINE));
        field.setText(initial);
        field.setSelection(initial.length());
        AlertDialog dialog = new AlertDialog.Builder(activity)
                .setView(field)
                .setPositiveButton("OK", this)
                .setNegativeButton("Cancel", this)
                .create();
        dialog.setOnDismissListener(this);
        dialog.getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE);
        dialog.show();
        field.requestFocus();
    }

    @Override
    public void onClick(DialogInterface dialog, int which) {
        if (which == DialogInterface.BUTTON_POSITIVE) {
            result = "T" + field.getText();
        }
    }

    @Override
    public void onDismiss(DialogInterface dialog) {
        if (result == null) {
            result = "E";
        }
    }
}
