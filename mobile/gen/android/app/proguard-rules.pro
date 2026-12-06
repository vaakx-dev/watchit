-keep class app.watchit.mobile.UpdateInstaller {
    public static void install(android.content.Context, java.lang.String);
}

-keep class app.watchit.mobile.NativePlayerController {
    public static void load(android.content.Context, java.lang.String);
    public static void play();
    public static void pause();
    public static void seek(long);
    public static void setSpeed(float);
    public static void setSubtitle(java.lang.String, java.lang.String, long);
    public static void setAudio(java.lang.String);
    public static void stop();
    public static void enterPip();
    public static java.lang.String stateJson();
    private static native void onStateChanged(java.lang.String);
}

-keep class app.watchit.mobile.WatchitTorrentService {
    public static void setActivity(android.content.Context, boolean, java.lang.String, java.lang.String);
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

