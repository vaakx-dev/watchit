-keep class app.watchit.mobile.UpdateInstaller {
    public static java.lang.String install(android.content.Context, java.lang.String);
}

-keep class app.watchit.mobile.NativePlayerController {
    public static void load(android.content.Context, java.lang.String);
    public static void play();
    public static void pause();
    public static void seek(long);
    public static void setSpeed(float);
    public static void setVolume(float);
    public static void setMuted(boolean);
    public static void setResizeMode(java.lang.String);
    public static void setSubtitleStyle(float, float, float);
    public static void setControlsVisible(boolean);
    public static void setSubtitle(java.lang.String, java.lang.String, long);
    public static void setAudio(java.lang.String);
    public static void stop();
    public static void enterPip();
    public static java.lang.String stateJson();
    private static native void onStateChanged(java.lang.String);
}

-keep class app.watchit.mobile.SystemBridge {
    public static void setOrientationLock(boolean);
    public static void setBrightness(float);
    public static float getBrightness(android.content.Context);
    public static void setVolume(android.content.Context, float);
    public static float getVolume(android.content.Context);
    public static java.lang.String storageInfo(android.content.Context);
    public static void haptic(java.lang.String);
    public static boolean isTv(android.content.Context);
    public static void showStartupLoading();
    public static void showStartupError(java.lang.String);
    public static void clearStartupOverlay();
    public static void reapplyWindowInsets();
    public static void setSystemBarsTheme(boolean);
    public static void copySensitiveText(android.content.Context, java.lang.String);
    public static void setShakeToReport(android.content.Context, boolean);
    public static boolean getShakeToReport(android.content.Context);
    public static void triggerReportProblem();
    public static java.lang.String diagnosticsText(android.content.Context);
    public static java.lang.String takePendingDeepLink();
    public static java.lang.String permissionsJson(android.content.Context);
    public static void requestPermission(java.lang.String);
    public static void openAppSettings();
    private static native void onDeepLink(java.lang.String);
    private static native void onPermissionsChanged(java.lang.String);
    private static native void onRetryStartup();
}

-keep class app.watchit.mobile.WatchitTorrentService {
    public static void setActivity(android.content.Context, boolean, java.lang.String, java.lang.String, int, boolean);
    private static native boolean onDownloadAction(java.lang.String);
}

-keep class app.watchit.mobile.NetworkMonitor {
    public static void start(android.content.Context);
    public static void stop();
    private static native void onNetworkChanged(java.lang.String);
}

-keep class app.watchit.mobile.WebAssets {
    public static void extract(android.content.Context, java.lang.String);
}

-keep class androidx.media3.decoder.ffmpeg.** { *; }
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }
