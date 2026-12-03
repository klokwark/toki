    // ---- Toki (scripts/android/toki_activity.java, put into miniquad's MainActivity by
    // scripts/build_apk.sh). The game itself is Rust (libtoki.so); this only does what has
    // to happen in Java on Android.

    /** Rust (src/android.rs): a level another app handed over, copied into the cache. */
    static native void tokiOpenFile(String path);
    /** Rust: the app went to / came back from the background (audio silent, song paused). */
    static native void tokiPaused(boolean paused);

    /** Where people put .toki files: Android/media/com.klokwark.toki/Levels (file managers
     *  and USB reach it; the app needs no storage permission for it). */
    private File tokiLevelsDir() {
        try {
            File[] media = getExternalMediaDirs();
            if (media != null && media.length > 0 && media[0] != null) {
                File d = new File(media[0], "Levels");
                d.mkdirs();
                if (d.isDirectory()) {
                    return d;
                }
            }
        } catch (Exception e) {
            Log.w("TOKI", "level folder: " + e);
        }
        return null;
    }

    /** The app's folders for the Rust side, as environment variables (before it starts). */
    private void tokiEnv() {
        try {
            String files = getFilesDir().getAbsolutePath();
            android.system.Os.setenv("HOME", files, true);
            android.system.Os.setenv("XDG_DATA_HOME", files + "/data", true);
            android.system.Os.setenv("XDG_CONFIG_HOME", files + "/config", true);
            android.system.Os.setenv("XDG_CACHE_HOME", getCacheDir().getAbsolutePath(), true);
            File levels = tokiLevelsDir();
            if (levels != null) {
                android.system.Os.setenv("TOKI_FOLDER", levels.getAbsolutePath(), true);
            }
        } catch (Exception e) {
            Log.w("TOKI", "env: " + e);
        }
    }

    /** "Open with Euphonia" / "Share to Euphonia": copy the file into the cache, hand it to Rust
     *  (which checks it's a level and imports it). */
    private void tokiHandleIntent(Intent intent) {
        if (intent == null) {
            return;
        }
        Uri uri = null;
        String action = intent.getAction();
        if (Intent.ACTION_VIEW.equals(action)) {
            uri = intent.getData();
        } else if (Intent.ACTION_SEND.equals(action)) {
            uri = (Uri) intent.getParcelableExtra(Intent.EXTRA_STREAM);
        }
        if (uri == null) {
            return;
        }
        intent.setAction(null); // once (not again when the activity comes back)
        try {
            File dir = new File(getCacheDir(), "incoming");
            dir.mkdirs();
            File out = new File(dir, "level-" + System.currentTimeMillis() + ".toki");
            InputStream in = getContentResolver().openInputStream(uri);
            if (in == null) {
                return;
            }
            OutputStream os = new FileOutputStream(out);
            byte[] buf = new byte[1 << 16];
            long total = 0;
            int n;
            while ((n = in.read(buf)) > 0 && total < (1L << 30)) {
                os.write(buf, 0, n);
                total += n;
            }
            os.close();
            in.close();
            tokiOpenFile(out.getAbsolutePath());
        } catch (Exception e) {
            Log.w("TOKI", "open: " + e);
        }
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        tokiHandleIntent(intent);
    }

    /** Full screen: status and navigation bars hidden. A swipe from an edge only shows them
     *  for a moment, so a stray swipe on the paddle slider doesn't leave the game. */
    private void tokiImmersive() {
        View decor = getWindow().getDecorView();
        if (Build.VERSION.SDK_INT >= 28) {
            LayoutParams p = getWindow().getAttributes();
            p.layoutInDisplayCutoutMode = LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
            getWindow().setAttributes(p);
        }
        if (Build.VERSION.SDK_INT >= 30) {
            getWindow().setDecorFitsSystemWindows(false);
            WindowInsetsController c = getWindow().getInsetsController();
            if (c != null) {
                c.hide(WindowInsets.Type.systemBars());
                c.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            }
        } else {
            decor.setSystemUiVisibility(View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                | View.SYSTEM_UI_FLAG_FULLSCREEN
                | View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN);
        }
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) {
            tokiImmersive();
        }
    }
