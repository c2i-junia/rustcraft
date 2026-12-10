package dev.rustcraft.game;

import android.content.pm.ApplicationInfo;
import android.os.Build;
import android.os.Bundle;
import android.os.SystemClock;
import android.text.InputType;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.EditorInfo;
import android.widget.FrameLayout;
import android.window.OnBackInvokedDispatcher;

import androidx.core.graphics.Insets;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.core.view.WindowInsetsControllerCompat;

import com.google.androidgamesdk.GameActivity;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;

/**
 * The game's activity: GameActivity, which runs the game's library (`crates/android`) and hands it
 * the touches, the keys and the text of the soft keyboard. What only the Java side can do is
 * here: the screen kept whole (no system bars, the game clear of a notch), Back made Escape, and
 * the arguments of a development launch.
 */
public class MainActivity extends GameActivity {
    /** Where the arguments of a development launch go, read by the game as it starts. */
    private static final String LAUNCH_ARGUMENTS = "launch-args.txt";

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        writeLaunchArguments();
        super.onCreate(savedInstanceState);
        hideSystemBars();
        // The soft keyboard leaves the game in sight above it, not a line of text of its own
        // over the whole screen: the game shows the text typed (`soft_keyboard.rs`)
        setImeEditorInfoFields(InputType.TYPE_CLASS_TEXT, 0, EditorInfo.IME_ACTION_DONE
                | EditorInfo.IME_FLAG_NO_EXTRACT_UI | EditorInfo.IME_FLAG_NO_FULLSCREEN);
        // Back pauses the game or closes a menu, as Escape does on a keyboard, instead of
        // leaving the game. From Android 13 on, Back comes here and no longer as a key.
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::pressEscape);
        }
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        // the bars come back with a swipe, and with the soft keyboard: hidden again after
        if (hasFocus) {
            hideSystemBars();
        }
    }

    /** Before Android 13, Back comes as a key: the game gets Escape instead. */
    @Override
    public boolean onKeyDown(int keyCode, KeyEvent event) {
        if (keyCode == KeyEvent.KEYCODE_BACK) {
            return super.onKeyDown(KeyEvent.KEYCODE_ESCAPE, asEscape(event));
        }
        return super.onKeyDown(keyCode, event);
    }

    @Override
    public boolean onKeyUp(int keyCode, KeyEvent event) {
        if (keyCode == KeyEvent.KEYCODE_BACK) {
            return super.onKeyUp(KeyEvent.KEYCODE_ESCAPE, asEscape(event));
        }
        return super.onKeyUp(keyCode, event);
    }

    private static KeyEvent asEscape(KeyEvent event) {
        return new KeyEvent(event.getDownTime(), event.getEventTime(), event.getAction(),
                KeyEvent.KEYCODE_ESCAPE, event.getRepeatCount(), event.getMetaState());
    }

    private void pressEscape() {
        long now = SystemClock.uptimeMillis();
        super.onKeyDown(KeyEvent.KEYCODE_ESCAPE,
                new KeyEvent(now, now, KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_ESCAPE, 0));
        super.onKeyUp(KeyEvent.KEYCODE_ESCAPE,
                new KeyEvent(now, now, KeyEvent.ACTION_UP, KeyEvent.KEYCODE_ESCAPE, 0));
    }

    /** The game fills the screen: no status bar, no navigation bar, until a swipe from an edge. */
    private void hideSystemBars() {
        WindowCompat.setDecorFitsSystemWindows(getWindow(), false);
        WindowInsetsControllerCompat controller =
                WindowCompat.getInsetsController(getWindow(), getWindow().getDecorView());
        controller.hide(WindowInsetsCompat.Type.systemBars());
        controller.setSystemBarsBehavior(
                WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
    }

    /**
     * Keeps the game's surface clear of the notch or the camera hole: its margins are the
     * display's cutout, black around it. The bars are hidden and the game draws its own UI from
     * the surface's edges, so the cutout is the one part of the screen it must stay clear of.
     */
    @Override
    public WindowInsetsCompat onApplyWindowInsets(View view, WindowInsetsCompat insets) {
        Insets cutout = insets.getInsets(WindowInsetsCompat.Type.displayCutout());
        ViewGroup.LayoutParams params = mSurfaceView.getLayoutParams();
        if (params instanceof FrameLayout.LayoutParams) {
            FrameLayout.LayoutParams frame = (FrameLayout.LayoutParams) params;
            if (frame.leftMargin != cutout.left || frame.topMargin != cutout.top
                    || frame.rightMargin != cutout.right || frame.bottomMargin != cutout.bottom) {
                frame.setMargins(cutout.left, cutout.top, cutout.right, cutout.bottom);
                mSurfaceView.setLayoutParams(frame);
            }
        }
        return super.onApplyWindowInsets(view, insets);
    }

    /**
     * The activity gets the touches in the window's coordinates, the game reads them in its
     * surface's: they move by the surface's margins (the cutout, `onApplyWindowInsets`), else
     * every touch lands that far beside what it points at.
     */
    @Override
    public boolean onTouchEvent(MotionEvent event) {
        MotionEvent onSurface = onSurface(event);
        boolean handled = super.onTouchEvent(onSurface);
        onSurface.recycle();
        return handled;
    }

    @Override
    public boolean onGenericMotionEvent(MotionEvent event) {
        if (!event.isFromSource(InputDevice.SOURCE_CLASS_POINTER)) {
            return super.onGenericMotionEvent(event);
        }
        MotionEvent onSurface = onSurface(event);
        boolean handled = super.onGenericMotionEvent(onSurface);
        onSurface.recycle();
        return handled;
    }

    private MotionEvent onSurface(MotionEvent event) {
        int[] origin = new int[2];
        mSurfaceView.getLocationInWindow(origin);
        MotionEvent copy = MotionEvent.obtain(event);
        copy.offsetLocation(-origin[0], -origin[1]);
        return copy;
    }

    /**
     * Writes the arguments of a development launch (`adb shell am start ... --es args "..."`,
     * which `just android` passes) where the game reads them, or removes those of the last one.
     * A release build takes none: another app could otherwise launch it with any.
     */
    private void writeLaunchArguments() {
        File file = new File(getFilesDir(), LAUNCH_ARGUMENTS);
        boolean debuggable = (getApplicationInfo().flags & ApplicationInfo.FLAG_DEBUGGABLE) != 0;
        String arguments = debuggable ? getIntent().getStringExtra("args") : null;
        if (arguments == null) {
            file.delete();
            return;
        }
        try (FileOutputStream out = new FileOutputStream(file)) {
            out.write(arguments.getBytes(StandardCharsets.UTF_8));
        } catch (IOException e) {
            file.delete();
        }
    }
}
