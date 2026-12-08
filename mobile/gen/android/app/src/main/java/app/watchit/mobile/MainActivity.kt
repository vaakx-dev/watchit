package app.watchit.mobile

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.media.AudioManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.webkit.WebView
import android.widget.Button
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import androidx.activity.OnBackPressedCallback
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.OptIn
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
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
  private var startupOverlay: FrameLayout? = null
  private var videoLayerActive = false
  private var orientationLocked = false
  private var currentResizeMode = "fit"
  private var subtitleFontScale = 1.0f
  private var subtitleBgOpacity = 0.75f
  private var subtitleBottomPadding = 0.08f
  private var customSubtitleStyleApplied = false
  private var controlsVisible = false
  private var webViewConfigured = false
  private var pipReceiverRegistered = false
  private var pendingUpdateApkPath: String? = null
  private var latestInsets: WindowInsetsCompat? = null
  private var lightSystemBars = false
  private val shakeDetector = ShakeDetector {
    runOnUiThread {
      if (!isFinishing && !isDestroyed) {
        ProblemReportFlow.showPrompt(this)
      }
    }
  }

  private val notificationPermissionLauncher = registerForActivityResult(
    ActivityResultContracts.RequestPermission()
  ) { _ ->
    SystemBridge.emitPermissionsChanged(this)
  }

  private val unknownSourcesLauncher = registerForActivityResult(
    ActivityResultContracts.StartActivityForResult()
  ) { _ ->
    onUnknownSourcesResult()
  }

  private val settingsReturnLauncher = registerForActivityResult(
    ActivityResultContracts.StartActivityForResult()
  ) { _ ->
    SystemBridge.emitPermissionsChanged(this)
  }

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
    private const val PREFS_PERMISSIONS = "watchit_permissions"
    private const val KEY_NOTIFICATIONS_REQUESTED = "notifications_requested"
    private const val CONTROLS_PADDING_BUMP = 0.14f
    private const val PAGE_BACKGROUND = 0xFF141414.toInt()

    @Volatile
    var current: MainActivity? = null
      private set
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge(
      statusBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
      navigationBarStyle = SystemBarStyle.dark(Color.TRANSPARENT)
    )
    super.onCreate(savedInstanceState)
    current = this
    volumeControlStream = AudioManager.STREAM_MUSIC
    configureEdgeToEdgeWindow()
    applyDarkSystemBars()
    installWindowInsets()
    registerBackHandler()
    registerPipReceiver()
    handleIncomingIntent(intent)
    showStartupLoading()
  }

  override fun onResume() {
    super.onResume()
    configureWebViewIfNeeded()
    reapplyWindowInsets()
    syncShakeDetector()
    SystemBridge.emitPermissionsChanged(this)
  }

  override fun onStop() {
    super.onStop()
    if (!isChangingConfigurations) {
      val inPip = Build.VERSION.SDK_INT >= Build.VERSION_CODES.N && isInPictureInPictureMode
      if (!inPip) {
        NativePlayerController.onActivityPause()
      }
    }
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
    configureWebViewIfNeeded()
    reapplyWindowInsets()
    if (hasFocus && videoLayerActive) {
      hideSystemBars()
    }
  }

  override fun onPause() {
    super.onPause()
    shakeDetector.stop()
  }

  override fun onUserLeaveHint() {
    super.onUserLeaveHint()
    if (NativePlayerController.isPlaying()) {
      NativePlayerController.enterPipSync(this)
    }
  }

  override fun onPictureInPictureModeChanged(
    isInPictureInPictureMode: Boolean,
    newConfig: Configuration
  ) {
    super.onPictureInPictureModeChanged(isInPictureInPictureMode, newConfig)
    findWebView()?.visibility = if (isInPictureInPictureMode) View.GONE else View.VISIBLE
    if (!isInPictureInPictureMode && videoLayerActive) {
      hideSystemBars()
    }
  }

  override fun dispatchKeyEvent(event: KeyEvent): Boolean {
    if (event.action == KeyEvent.ACTION_DOWN && videoLayerActive) {
      when (event.keyCode) {
        KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE -> {
          NativePlayerController.togglePlayPause()
          return true
        }
        KeyEvent.KEYCODE_MEDIA_PLAY -> {
          NativePlayerController.play()
          return true
        }
        KeyEvent.KEYCODE_MEDIA_PAUSE -> {
          NativePlayerController.pause()
          return true
        }
        KeyEvent.KEYCODE_MEDIA_FAST_FORWARD -> {
          NativePlayerController.seekRelative(10_000L)
          return true
        }
        KeyEvent.KEYCODE_MEDIA_REWIND -> {
          NativePlayerController.seekRelative(-10_000L)
          return true
        }
      }
    }
    return super.dispatchKeyEvent(event)
  }

  override fun onDestroy() {
    shakeDetector.stop()
    unregisterPipReceiver()
    NetworkMonitor.stop()
    NativePlayerController.release()
    clearStartupOverlay()
    playerView = null
    videoLayerActive = false
    orientationLocked = false
    pendingUpdateApkPath = null
    if (current === this) {
      current = null
    }
    super.onDestroy()
  }

  fun showStartupLoading() {
    val root = findViewById<FrameLayout>(android.R.id.content) ?: return
    clearStartupOverlay()
    val overlay = FrameLayout(this).apply {
      setBackgroundColor(PAGE_BACKGROUND)
      layoutParams = FrameLayout.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        ViewGroup.LayoutParams.MATCH_PARENT
      )
    }
    val spinner = ProgressBar(this).apply {
      isIndeterminate = true
      layoutParams = FrameLayout.LayoutParams(
        ViewGroup.LayoutParams.WRAP_CONTENT,
        ViewGroup.LayoutParams.WRAP_CONTENT,
        Gravity.CENTER
      )
    }
    overlay.addView(spinner)
    root.addView(overlay)
    startupOverlay = overlay
  }

  fun showStartupError(message: String) {
    DiagnosticsLog.append(this, "startup", message)
    val root = findViewById<FrameLayout>(android.R.id.content) ?: return
    clearStartupOverlay()
    val overlay = FrameLayout(this).apply {
      setBackgroundColor(PAGE_BACKGROUND)
      layoutParams = FrameLayout.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        ViewGroup.LayoutParams.MATCH_PARENT
      )
    }
    val box = LinearLayout(this).apply {
      orientation = LinearLayout.VERTICAL
      gravity = Gravity.CENTER
      setPadding(64, 64, 64, 64)
      layoutParams = FrameLayout.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        ViewGroup.LayoutParams.WRAP_CONTENT,
        Gravity.CENTER
      )
    }
    val title = TextView(this).apply {
      text = "Unable to start Watchit"
      setTextColor(Color.parseColor("#F2F2F2"))
      textSize = 18f
      gravity = Gravity.CENTER
    }
    val detail = TextView(this).apply {
      text = message
      setTextColor(Color.parseColor("#969696"))
      textSize = 14f
      gravity = Gravity.CENTER
      setPadding(0, 16, 0, 32)
    }
    val density = resources.displayMetrics.density.coerceAtLeast(1f)
    val retryBg = GradientDrawable().apply {
      shape = GradientDrawable.RECTANGLE
      cornerRadius = 6f * density
      setColor(Color.parseColor("#F2F2F2"))
    }
    val retry = Button(this).apply {
      text = "Retry"
      isAllCaps = false
      textSize = 14f
      setTextColor(PAGE_BACKGROUND)
      background = retryBg
      elevation = 0f
      stateListAnimator = null
      setPadding((20 * density).toInt(), 0, (20 * density).toInt(), 0)
      layoutParams = LinearLayout.LayoutParams(
        ViewGroup.LayoutParams.WRAP_CONTENT,
        (36 * density).toInt()
      )
      setOnClickListener {
        showStartupLoading()
        SystemBridge.emitRetryStartup()
      }
    }
    box.addView(title)
    box.addView(detail)
    box.addView(retry)
    overlay.addView(box)
    root.addView(overlay)
    startupOverlay = overlay
  }

  fun clearStartupOverlay() {
    val existing = startupOverlay ?: return
    (existing.parent as? ViewGroup)?.removeView(existing)
    startupOverlay = null
    configureWebViewIfNeeded()
    reapplyWindowInsets()
  }

  fun requestNotificationsIfNeeded() {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
    val granted = ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) ==
      PackageManager.PERMISSION_GRANTED
    if (granted) return
    val prefs = getSharedPreferences(PREFS_PERMISSIONS, MODE_PRIVATE)
    if (prefs.getBoolean(KEY_NOTIFICATIONS_REQUESTED, false)) return
    prefs.edit().putBoolean(KEY_NOTIFICATIONS_REQUESTED, true).apply()
    notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
  }

  fun requestPermission(name: String) {
    when (name) {
      "notifications" -> requestNotificationsPermission()
      "install_updates" -> requestInstallUpdatesPermission()
      "battery_optimization" -> requestBatteryOptimizationExemption()
    }
  }

  fun requestUnknownSourcesAndInstall(apkPath: String) {
    pendingUpdateApkPath = apkPath
    requestInstallUpdatesPermission()
  }

  fun openAppSettings() {
    val intent = Intent(
      Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
      Uri.parse("package:$packageName")
    )
    launchSettingsIntent(intent)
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
    val root = findViewById<FrameLayout>(android.R.id.content)
    val view = playerView ?: if (active) ensurePlayerView() else null
    view?.visibility = if (active) View.VISIBLE else View.GONE
    val webView = findWebView()
    if (webView != null) {
      webView.setBackgroundColor(if (active) Color.TRANSPARENT else PAGE_BACKGROUND)
      var ancestor: android.view.ViewParent? = webView.parent
      while (ancestor is View && ancestor !== root) {
        ancestor.setBackgroundColor(if (active) Color.TRANSPARENT else PAGE_BACKGROUND)
        ancestor = ancestor.getParent()
      }
      if (active) {
        webView.bringToFront()
        (webView.parent as? View)?.bringToFront()
      }
    }
    if (active) {
      if (!orientationLocked) {
        requestedOrientation = playbackLandscapeOrientation()
      }
      hideSystemBars()
    } else {
      orientationLocked = false
      controlsVisible = false
      requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_FULL_USER
      setKeepScreenOn(false)
      showSystemBars()
    }
    requestInsetsUpdate()
  }

  fun setSystemBarsTheme(light: Boolean) {
    lightSystemBars = light
    if (!videoLayerActive) {
      applyDarkSystemBars()
    }
  }

  fun syncShakeDetector() {
    if (SystemBridge.getShakeToReport(this)) {
      shakeDetector.start(this)
    } else {
      shakeDetector.stop()
    }
  }

  fun triggerProblemReport() {
    ProblemReportFlow.captureAndOpenMarkup(this)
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
      locked && videoLayerActive -> ActivityInfo.SCREEN_ORIENTATION_USER_LANDSCAPE
      locked -> ActivityInfo.SCREEN_ORIENTATION_LOCKED
      videoLayerActive -> playbackLandscapeOrientation()
      else -> ActivityInfo.SCREEN_ORIENTATION_FULL_USER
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
    customSubtitleStyleApplied = true
    playerView?.let { applySubtitleStyle(it) }
  }

  fun setControlsVisible(visible: Boolean) {
    controlsVisible = visible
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

  private fun isAutoRotateEnabled(): Boolean =
    Settings.System.getInt(contentResolver, Settings.System.ACCELEROMETER_ROTATION, 1) == 1

  private fun playbackLandscapeOrientation(): Int =
    if (isAutoRotateEnabled()) {
      ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
    } else {
      ActivityInfo.SCREEN_ORIENTATION_USER_LANDSCAPE
    }

  private fun configureWebViewIfNeeded() {
    if (webViewConfigured) return
    val webView = findWebView() ?: return
    webView.overScrollMode = View.OVER_SCROLL_NEVER
    webView.settings.setSupportZoom(false)
    webView.settings.builtInZoomControls = false
    webView.isHapticFeedbackEnabled = true
    webViewConfigured = true
  }

  private fun requestNotificationsPermission() {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
      SystemBridge.emitPermissionsChanged(this)
      return
    }
    val granted = ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) ==
      PackageManager.PERMISSION_GRANTED
    if (granted) {
      SystemBridge.emitPermissionsChanged(this)
      return
    }
    val prefs = getSharedPreferences(PREFS_PERMISSIONS, MODE_PRIVATE)
    val requestedBefore = prefs.getBoolean(KEY_NOTIFICATIONS_REQUESTED, false)
    val shouldPrompt = !requestedBefore ||
      ActivityCompat.shouldShowRequestPermissionRationale(this, Manifest.permission.POST_NOTIFICATIONS)
    if (shouldPrompt) {
      prefs.edit().putBoolean(KEY_NOTIFICATIONS_REQUESTED, true).apply()
      notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
      return
    }
    openNotificationSettings()
  }

  private fun openNotificationSettings() {
    val intent = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
        .putExtra(Settings.EXTRA_APP_PACKAGE, packageName)
    } else {
      Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName"))
    }
    launchSettingsIntent(intent)
  }

  private fun requestInstallUpdatesPermission() {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O || packageManager.canRequestPackageInstalls()) {
      onUnknownSourcesResult()
      return
    }
    val intent = Intent(
      Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
      Uri.parse("package:$packageName")
    )
    try {
      unknownSourcesLauncher.launch(intent)
    } catch (_: ActivityNotFoundException) {
      openAppSettings()
    }
  }

  private fun onUnknownSourcesResult() {
    SystemBridge.emitPermissionsChanged(this)
    val pendingPath = pendingUpdateApkPath ?: return
    val allowed = Build.VERSION.SDK_INT < Build.VERSION_CODES.O || packageManager.canRequestPackageInstalls()
    if (allowed) {
      pendingUpdateApkPath = null
      UpdateInstaller.launchApkInstaller(applicationContext, pendingPath)
    }
  }

  private fun requestBatteryOptimizationExemption() {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) {
      SystemBridge.emitPermissionsChanged(this)
      return
    }
    val power = getSystemService(Context.POWER_SERVICE) as? PowerManager
    if (power != null && power.isIgnoringBatteryOptimizations(packageName)) {
      SystemBridge.emitPermissionsChanged(this)
      return
    }
    val direct = Intent(
      Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
      Uri.parse("package:$packageName")
    )
    try {
      settingsReturnLauncher.launch(direct)
    } catch (_: ActivityNotFoundException) {
      launchSettingsIntent(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
    }
  }

  private fun launchSettingsIntent(intent: Intent) {
    try {
      settingsReturnLauncher.launch(intent)
    } catch (_: ActivityNotFoundException) {
      val fallback = Intent(
        Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
        Uri.parse("package:$packageName")
      )
      try {
        settingsReturnLauncher.launch(fallback)
      } catch (_: ActivityNotFoundException) {
      }
    }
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
    val effectivePadding = if (controlsVisible) {
      (subtitleBottomPadding + CONTROLS_PADDING_BUMP).coerceAtMost(0.45f)
    } else {
      subtitleBottomPadding
    }
    subView.setBottomPaddingFraction(effectivePadding)
    if (!customSubtitleStyleApplied) {
      subView.setApplyEmbeddedStyles(true)
      subView.setApplyEmbeddedFontSizes(true)
      return
    }
    subView.setApplyEmbeddedStyles(true)
    subView.setApplyEmbeddedFontSizes(false)
    subView.setFractionalTextSize(SubtitleView.DEFAULT_TEXT_SIZE_FRACTION * subtitleFontScale)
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

  fun reapplyWindowInsets() {
    val insets = latestInsets
    if (insets != null) {
      injectWindowInsets(insets)
      return
    }
    requestInsetsUpdate()
  }

  private fun configureEdgeToEdgeWindow() {
    WindowCompat.setDecorFitsSystemWindows(window, false)
    @Suppress("DEPRECATION")
    window.statusBarColor = Color.TRANSPARENT
    @Suppress("DEPRECATION")
    window.navigationBarColor = Color.TRANSPARENT
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
      window.isStatusBarContrastEnforced = false
      window.isNavigationBarContrastEnforced = false
    }
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
      window.attributes = window.attributes.apply {
        layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
      }
    } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
      window.attributes = window.attributes.apply {
        layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
      }
    }
  }

  private fun pxToCssPx(px: Int, density: Float): Int =
    kotlin.math.ceil(px / density).toInt().coerceAtLeast(0)

  private fun injectWindowInsets(insets: WindowInsetsCompat) {
    val webView = findWebView() ?: return
    val density = resources.displayMetrics.density.coerceAtLeast(1f)
    val cutout = insets.getInsets(WindowInsetsCompat.Type.displayCutout())
    val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
    val safeSource = if (videoLayerActive) {
      cutout
    } else {
      insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
    }
    val safeTop = pxToCssPx(safeSource.top, density)
    val safeRight = pxToCssPx(safeSource.right, density)
    val safeBottom = if (ime.bottom > 0) 0 else pxToCssPx(safeSource.bottom, density)
    val safeLeft = pxToCssPx(safeSource.left, density)
    val cutoutTop = pxToCssPx(cutout.top, density)
    val cutoutRight = pxToCssPx(cutout.right, density)
    val cutoutBottom = pxToCssPx(cutout.bottom, density)
    val cutoutLeft = pxToCssPx(cutout.left, density)
    val imeBottom = pxToCssPx(ime.bottom, density)
    val script = "(function(){var s=document.documentElement&&document.documentElement.style;if(!s)return;" +
      "s.setProperty('--safe-top','${safeTop}px');" +
      "s.setProperty('--safe-right','${safeRight}px');" +
      "s.setProperty('--safe-bottom','${safeBottom}px');" +
      "s.setProperty('--safe-left','${safeLeft}px');" +
      "s.setProperty('--cutout-top','${cutoutTop}px');" +
      "s.setProperty('--cutout-right','${cutoutRight}px');" +
      "s.setProperty('--cutout-bottom','${cutoutBottom}px');" +
      "s.setProperty('--cutout-left','${cutoutLeft}px');" +
      "s.setProperty('--ime-bottom','${imeBottom}px');})()"
    webView.evaluateJavascript(script, null)
  }

  private fun installWindowInsets() {
    val root = findViewById<View>(android.R.id.content) ?: return
    root.setBackgroundColor(PAGE_BACKGROUND)
    ViewCompat.setOnApplyWindowInsetsListener(root) { view, insets ->
      latestInsets = insets
      injectWindowInsets(insets)
      val imeBottom = if (videoLayerActive) 0 else insets.getInsets(WindowInsetsCompat.Type.ime()).bottom
      if (view.paddingLeft != 0 || view.paddingTop != 0 || view.paddingRight != 0 || view.paddingBottom != imeBottom) {
        view.setPadding(0, 0, 0, imeBottom)
      }
      insets
    }
    ViewCompat.requestApplyInsets(root)
  }

  private fun requestInsetsUpdate() {
    val root = findViewById<View>(android.R.id.content) ?: return
    ViewCompat.requestApplyInsets(root)
  }

  private fun applyDarkSystemBars() {
    val useLightIcons = lightSystemBars && !videoLayerActive
    val controller = WindowInsetsControllerCompat(window, window.decorView)
    controller.isAppearanceLightStatusBars = useLightIcons
    controller.isAppearanceLightNavigationBars = useLightIcons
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
    applyDarkSystemBars()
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
