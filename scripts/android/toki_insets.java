        // ---- Toki: keep the game out of the notch and the system gesture strip at the bottom,
        // so the paddle slider never starts "swipe up to go home"; the keyboard still pushes
        // the game up. Back swipes from the side edges are switched off along the bottom (where
        // the slider is; Android allows 200dp per edge). Replaces miniquad's padding below.
        if (v != null) {
            int l = 0, t = 0, r = 0, b = 0;
            if (Build.VERSION.SDK_INT >= 30) {
                Insets cut = insets.getInsets(WindowInsets.Type.displayCutout());
                Insets gest = insets.getInsets(WindowInsets.Type.mandatorySystemGestures());
                Insets ime = insets.getInsets(WindowInsets.Type.ime());
                l = cut.left;
                t = cut.top;
                r = cut.right;
                b = Math.max(Math.max(cut.bottom, gest.bottom), ime.bottom);
            } else {
                if (Build.VERSION.SDK_INT >= 29) {
                    b = insets.getMandatorySystemGestureInsets().bottom;
                }
                if (Build.VERSION.SDK_INT >= 28 && insets.getDisplayCutout() != null) {
                    DisplayCutout dc = insets.getDisplayCutout();
                    l = dc.getSafeInsetLeft();
                    t = dc.getSafeInsetTop();
                    r = dc.getSafeInsetRight();
                    b = Math.max(b, dc.getSafeInsetBottom());
                }
                b = Math.max(b, insets.getSystemWindowInsetBottom() > 200 ? insets.getSystemWindowInsetBottom() : 0);
            }
            v.setPadding(l, t, r, b);
            if (Build.VERSION.SDK_INT >= 29) {
                int ex = (int) (200 * v.getResources().getDisplayMetrics().density);
                java.util.List<android.graphics.Rect> rects = new java.util.ArrayList<>();
                rects.add(new android.graphics.Rect(0, Math.max(0, v.getHeight() - ex), v.getWidth(), v.getHeight()));
                v.setSystemGestureExclusionRects(rects);
            }
            return insets;
        }
