package app.watchit.mobile

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.graphics.Color
import android.media.AudioManager
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.webkit.WebView
import android.widget.FrameLayout
import androidx.activity.OnBackPressedCallback
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.annotation.OptIn
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.media3.common.util.UnstableApi
import androidx.media3.ui.AspectRatioFrameLayout
import androidx.media3.ui.CaptionStyleCompat
import androidx.media3.ui.PlayerView
import androidx.media3.ui.SubtitleView

@OptIn(UnstableApi::class)
class MainActivity : TauriActivity() {
  private var playerView: PlayerView? = null
  private var videoLayerActive = false
  private var orientationLocked = false
  private var currentResizeMode = "fit"
  private var subtitleFontScale = 1.0f
  private var subtitleBgOpacity = 0.75f
  private var subtitleBottomPadding = 0.08f
  private var pipReceiverRegistered = false

  private val pipActionReceiver = object : BroadcastReceiver() {
    override fun onReceive(context: Context?, intent: Intent?) {
      when (intent?.action) {
        NativePlayerController.ACTION_PIP_SEEK_BACK -> NativePlayerController.seekRelative(-10_000L)
        NativePlayerController.ACTION_PIP_TOGGLE_PLAY -> NativePlayerController.togglePlayPause()
        NativePlayerController.ACTION_PIP_SEEK_FORWARD -> NativePlayerController.seekRelative(10_000L)
      }
    }
  }

  companion object {
    @Volatile
    var current: MainActivity? = null
      private set
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge(
      statusBarStyle = SystemBarStyle.dark(Color.BLACK),
      navigationBarStyle = SystemBarStyle.dark(Color.BLACK)
    )
    super.onCreate(savedInstanceState)
    current = this
    volumeControlStream = AudioManager.STREAM_MUSIC
    applyDarkSystemBars()
    installWindowInsets()
    registerBackHandler()
    registerPipReceiver()
    handleIncomingIntent(intent)
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    setIntent(intent)
    handleIncomingIntent(intent)
  }

  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    requestInsetsUpdate()
  }

  override fun onWindowFocusChanged(hasFocus: Boolean) {
    super.onWindowFocusChanged(hasFocus)
    if (hasFocus && videoLayerActive) {
      hideSystemBars()
    }
  }

  override fun onPause() {
    super.onPause()
    val inPip = Build.VERSION.SDK_INT >= Build.VERSION_CODES.N && isInPictureInPictureMode
    if (!inPip) {
      NativePlayerController.onActivityPause()
    }
  }

  override fun onUserLeaveHint() {
    super.onUserLeaveHint()
    if (NativePlayerController.isPlaying()) {
      NativePlayerController.enterPip()
    }
  }

  override fun onPictureInPictureModeChanged(
    isInPictureInPictureMode: Boolean,
    newConfig: Configuration
  ) {
    super.onPictureInPictureModeChanged(isInPictureInPictureMode, newConfig)
    findWebView()?.visibility = if (isInPictureInPictureMode) View.GONE else View.VISIBLE
  }

  override fun onDestroy() {
    unregisterPipReceiver()
    NetworkMonitor.stop()
    NativePlayerController.release()
    playerView = null
    videoLayerActive = false
    orientationLocked = false
    if (current === this) {
      current = null
    }
    super.onDestroy()
  }

  fun ensurePlayerView(): PlayerView {
    playerView?.let { return it }
    val root = findViewById<FrameLayout>(android.R.id.content)
    val view = PlayerView(this).apply {
      useController = false
      setBackgroundColor(Color.BLACK)
      visibility = View.GONE
      layoutParams = FrameLayout.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        ViewGroup.LayoutParams.MATCH_PARENT
      )
    }
    root.addView(view, 0)
    playerView = view
    applyResizeMode(view, currentResizeMode)
    applySubtitleStyle(view)
    return view
  }

  fun setVideoLayerActive(active: Boolean) {
    videoLayerActive = active
    val view = playerView ?: if (active) ensurePlayerView() else null
    view?.visibility = if (active) View.VISIBLE else View.GONE
    findWebView()?.setBackgroundColor(if (active) Color.TRANSPARENT else Color.BLACK)
    if (active) {
      if (!orientationLocked) {
        requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
      }
      hideSystemBars()
    } else {
      orientationLocked = false
      requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
      setKeepScreenOn(false)
      showSystemBars()
    }
    requestInsetsUpdate()
  }

  fun setKeepScreenOn(keepOn: Boolean) {
    if (keepOn) {
      window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    } else {
      window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    }
  }

  fun setOrientationLock(locked: Boolean) {
    orientationLocked = locked
    requestedOrientation = when {
      locked -> ActivityInfo.SCREEN_ORIENTATION_LOCKED
      videoLayerActive -> ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
      else -> ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
    }
  }

  fun setResizeMode(mode: String) {
    currentResizeMode = mode
    playerView?.let { applyResizeMode(it, mode) }
  }

  fun setSubtitleStyle(fontScale: Float, bgOpacity: Float, bottomPaddingFraction: Float) {
    subtitleFontScale = fontScale.coerceIn(0.5f, 2.5f)
    subtitleBgOpacity = bgOpacity.coerceIn(0f, 1f)
    subtitleBottomPadding = bottomPaddingFraction.coerceIn(0f, 0.4f)
    playerView?.let { applySubtitleStyle(it) }
  }

  fun setBrightness(level: Float) {
    val params = window.attributes
    params.screenBrightness = if (level < 0f) {
      WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE
    } else {
      level.coerceIn(0f, 1f)
    }
    window.attributes = params
  }

  fun getBrightness(): Float {
    val currentLevel = window.attributes.screenBrightness
    if (currentLevel >= 0f) {
      return currentLevel.coerceIn(0f, 1f)
    }
    return SystemBridge.readSystemBrightness(this)
  }

  private fun registerBackHandler() {
    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        val webView = findWebView()
        if (webView == null) {
          handleUnhandledBack(null)
          return
        }
        val script = "(function(){try{return !!(window.__watchitHandleBack && window.__watchitHandleBack());}catch(e){return false;}})()"
        webView.evaluateJavascript(script) { result ->
          if (result != "true") {
            handleUnhandledBack(webView)
          }
        }
      }
    })
  }

  private fun handleUnhandledBack(webView: WebView?) {
    SystemBridge.emitBack()
    if (videoLayerActive) {
      NativePlayerController.stop()
      return
    }
    if (webView != null && webView.canGoBack()) {
      webView.goBack()
      return
    }
    moveTaskToBack(true)
  }

  private fun registerPipReceiver() {
    if (pipReceiverRegistered) return
    val filter = IntentFilter().apply {
      addAction(NativePlayerController.ACTION_PIP_SEEK_BACK)
      addAction(NativePlayerController.ACTION_PIP_TOGGLE_PLAY)
      addAction(NativePlayerController.ACTION_PIP_SEEK_FORWARD)
    }
    ContextCompat.registerReceiver(this, pipActionReceiver, filter, ContextCompat.RECEIVER_NOT_EXPORTED)
    pipReceiverRegistered = true
  }

  private fun unregisterPipReceiver() {
    if (!pipReceiverRegistered) return
    try {
      unregisterReceiver(pipActionReceiver)
    } catch (_: IllegalArgumentException) {
    }
    pipReceiverRegistered = false
  }

  private fun handleIncomingIntent(intent: Intent?) {
    if (intent == null) return
    val target = when (intent.action) {
      Intent.ACTION_VIEW -> intent.dataString
      Intent.ACTION_SEND -> intent.getStringExtra(Intent.EXTRA_TEXT)
      else -> null
    }
    val trimmed = target?.trim().orEmpty()
    if (trimmed.isNotEmpty()) {
      SystemBridge.emitDeepLink(trimmed)
    }
  }

  private fun applyResizeMode(view: PlayerView, mode: String) {
    view.resizeMode = when (mode) {
      "zoom" -> AspectRatioFrameLayout.RESIZE_MODE_ZOOM
      "fill" -> AspectRatioFrameLayout.RESIZE_MODE_FILL
      else -> AspectRatioFrameLayout.RESIZE_MODE_FIT
    }
  }

  private fun applySubtitleStyle(view: PlayerView) {
    val subView = view.subtitleView ?: return
    subView.setApplyEmbeddedStyles(false)
    subView.setApplyEmbeddedFontSizes(false)
    subView.setFractionalTextSize(SubtitleView.DEFAULT_TEXT_SIZE_FRACTION * subtitleFontScale)
    subView.setBottomPaddingFraction(subtitleBottomPadding)
    val bgAlpha = (subtitleBgOpacity * 255f).toInt().coerceIn(0, 255)
    val style = CaptionStyleCompat(
      Color.WHITE,
      Color.argb(bgAlpha, 0, 0, 0),
      Color.TRANSPARENT,
      CaptionStyleCompat.EDGE_TYPE_OUTLINE,
      Color.BLACK,
      null
    )
    subView.setStyle(style)
  }

  private fun installWindowInsets() {
    val root = findViewById<View>(android.R.id.content) ?: return
    root.setBackgroundColor(Color.BLACK)
    ViewCompat.setOnApplyWindowInsetsListener(root) { view, insets ->
      if (videoLayerActive) {
        view.setPadding(0, 0, 0, 0)
        insets
      } else {
        val types = WindowInsetsCompat.Type.systemBars() or
          WindowInsetsCompat.Type.displayCutout() or
          WindowInsetsCompat.Type.ime()
        val bars = insets.getInsets(types)
        view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
        WindowInsetsCompat.CONSUMED
      }
    }
    ViewCompat.requestApplyInsets(root)
  }

  private fun requestInsetsUpdate() {
    val root = findViewById<View>(android.R.id.content) ?: return
    if (videoLayerActive) {
      root.setPadding(0, 0, 0, 0)
    }
    ViewCompat.requestApplyInsets(root)
  }

  private fun applyDarkSystemBars() {
    val controller = WindowInsetsControllerCompat(window, window.decorView)
    controller.isAppearanceLightStatusBars = false
    controller.isAppearanceLightNavigationBars = false
  }

  private fun hideSystemBars() {
    val controller = WindowInsetsControllerCompat(window, window.decorView)
    controller.systemBarsBehavior =
      WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
    controller.hide(WindowInsetsCompat.Type.systemBars())
  }

  private fun showSystemBars() {
    val controller = WindowInsetsControllerCompat(window, window.decorView)
    controller.show(WindowInsetsCompat.Type.systemBars())
    controller.isAppearanceLightStatusBars = false
    controller.isAppearanceLightNavigationBars = false
  }

  private fun findWebView(): WebView? {
    val root = findViewById<ViewGroup>(android.R.id.content) ?: return null
    return findWebViewIn(root)
  }

  private fun findWebViewIn(group: ViewGroup): WebView? {
    for (i in 0 until group.childCount) {
      val child = group.getChildAt(i)
      if (child is WebView) return child
      if (child is ViewGroup) {
        val found = findWebViewIn(child)
        if (found != null) return found
      }
    }
    return null
  }
}
