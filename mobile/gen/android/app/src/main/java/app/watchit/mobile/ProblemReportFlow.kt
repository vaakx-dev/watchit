package app.watchit.mobile

import android.app.Activity
import android.app.Dialog
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.view.Gravity
import android.view.PixelCopy
import android.view.View
import android.view.ViewGroup
import android.view.Window
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.core.content.FileProvider
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream

object ProblemReportFlow {
  private const val REPORTS_DIR = "reports"
  private const val MAX_KEPT_REPORTS = 3

  private const val COLOR_PAGE = 0xFF141414.toInt()
  private const val COLOR_SURFACE = 0xFF1F1F1F.toInt()
  private const val COLOR_RAISED = 0xFF2A2A2A.toInt()
  private const val COLOR_SELECTED = 0xFF4A4A4A.toInt()
  private const val COLOR_INK = 0xFFF2F2F2.toInt()
  private const val COLOR_MUTED = 0xFF969696.toInt()
  private const val COLOR_BORDER = 0xFF343434.toInt()
  private const val COLOR_SCRIM = 0x66000000

  private var activeDialog: Dialog? = null

  fun showPrompt(activity: Activity) {
    if (activeDialog?.isShowing == true || activity.isFinishing || activity.isDestroyed) return
    val dialog = Dialog(activity)
    dialog.requestWindowFeature(Window.FEATURE_NO_TITLE)
    dialog.window?.setBackgroundDrawable(ColorDrawable(COLOR_SCRIM))
    dialog.setCanceledOnTouchOutside(true)

    val card = LinearLayout(activity).apply {
      orientation = LinearLayout.VERTICAL
      setPadding(dp(activity, 16), dp(activity, 16), dp(activity, 16), dp(activity, 16))
      background = roundedRect(activity, COLOR_SURFACE, COLOR_BORDER, 8f)
      layoutParams = LinearLayout.LayoutParams(dp(activity, 320), ViewGroup.LayoutParams.WRAP_CONTENT)
    }

    val title = TextView(activity).apply {
      text = "Report a problem?"
      setTextColor(COLOR_INK)
      textSize = 15f
      paint.isFakeBoldText = true
    }

    val body = TextView(activity).apply {
      text = "Capture a screenshot and optional diagnostics to share."
      setTextColor(COLOR_MUTED)
      textSize = 13f
      setPadding(0, dp(activity, 6), 0, dp(activity, 16))
    }

    val actions = LinearLayout(activity).apply {
      orientation = LinearLayout.HORIZONTAL
      gravity = Gravity.END
    }

    val dismissBtn = secondaryButton(activity, "Dismiss") {
      dialog.dismiss()
    }
    val reportBtn = primaryButton(activity, "Report") {
      dialog.dismiss()
      captureAndOpenMarkup(activity)
    }.apply {
      layoutParams = LinearLayout.LayoutParams(
        ViewGroup.LayoutParams.WRAP_CONTENT,
        dp(activity, 36)
      ).apply {
        marginStart = dp(activity, 8)
      }
    }

    actions.addView(dismissBtn)
    actions.addView(reportBtn)
    card.addView(title)
    card.addView(body)
    card.addView(actions)

    dialog.setContentView(card)
    dialog.setOnDismissListener { activeDialog = null }
    activeDialog = dialog
    dialog.show()
  }

  fun captureAndOpenMarkup(activity: Activity) {
    if (activity.isFinishing || activity.isDestroyed) return
    captureScreenshot(activity) { bitmap ->
      if (activity.isFinishing || activity.isDestroyed) {
        bitmap?.recycle()
        return@captureScreenshot
      }
      if (bitmap == null) {
        showDetailsDialog(activity, null)
      } else {
        showMarkupDialog(activity, bitmap)
      }
    }
  }

  private fun captureScreenshot(activity: Activity, callback: (Bitmap?) -> Unit) {
    val decor = activity.window?.decorView
    if (decor == null || decor.width <= 0 || decor.height <= 0) {
      callback(null)
      return
    }
    val bitmap = Bitmap.createBitmap(decor.width, decor.height, Bitmap.Config.ARGB_8888)
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      try {
        PixelCopy.request(
          activity.window,
          bitmap,
          { result ->
            if (result == PixelCopy.SUCCESS) {
              callback(bitmap)
            } else {
              drawDecorFallback(decor, bitmap)
              callback(bitmap)
            }
          },
          Handler(Looper.getMainLooper())
        )
        return
      } catch (_: Exception) {
      }
    }
    drawDecorFallback(decor, bitmap)
    callback(bitmap)
  }

  private fun drawDecorFallback(decor: View, bitmap: Bitmap) {
    try {
      val canvas = Canvas(bitmap)
      decor.draw(canvas)
    } catch (_: Exception) {
    }
  }

  private fun showMarkupDialog(activity: Activity, screenshot: Bitmap) {
    val dialog = Dialog(activity, android.R.style.Theme_Black_NoTitleBar_Fullscreen)
    dialog.setCancelable(true)

    val root = LinearLayout(activity).apply {
      orientation = LinearLayout.VERTICAL
      setBackgroundColor(COLOR_PAGE)
      layoutParams = ViewGroup.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        ViewGroup.LayoutParams.MATCH_PARENT
      )
    }

    lateinit var canvasView: MarkupCanvasView
    canvasView = MarkupCanvasView(activity, screenshot) { nx, ny ->
      showTextLabelPrompt(activity) { text ->
        canvasView.addTextLabel(nx, ny, text)
      }
    }.apply {
      layoutParams = LinearLayout.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        0,
        1f
      )
    }

    val topBar = LinearLayout(activity).apply {
      orientation = LinearLayout.HORIZONTAL
      gravity = Gravity.CENTER_VERTICAL
      setBackgroundColor(COLOR_SURFACE)
      setPadding(dp(activity, 12), dp(activity, 10), dp(activity, 12), dp(activity, 10))
    }

    val cancelBtn = secondaryButton(activity, "Cancel") {
      dialog.dismiss()
      screenshot.recycle()
    }
    val heading = TextView(activity).apply {
      text = "Mark up screenshot"
      setTextColor(COLOR_INK)
      textSize = 15f
      paint.isFakeBoldText = true
      gravity = Gravity.CENTER
      layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
    }
    val nextBtn = primaryButton(activity, "Next") {
      val annotated = canvasView.renderAnnotatedBitmap()
      dialog.dismiss()
      screenshot.recycle()
      showDetailsDialog(activity, annotated)
    }

    topBar.addView(cancelBtn)
    topBar.addView(heading)
    topBar.addView(nextBtn)

    val toolBar = LinearLayout(activity).apply {
      orientation = LinearLayout.HORIZONTAL
      gravity = Gravity.CENTER
      setBackgroundColor(COLOR_SURFACE)
      setPadding(dp(activity, 12), dp(activity, 10), dp(activity, 12), dp(activity, 16))
    }

    lateinit var drawBtn: Button
    lateinit var textBtn: Button
    lateinit var hideBtn: Button

    fun syncToolButtons() {
      styleToolChip(activity, drawBtn, canvasView.tool == MarkupCanvasView.Tool.DRAW)
      styleToolChip(activity, textBtn, canvasView.tool == MarkupCanvasView.Tool.TEXT)
      styleToolChip(activity, hideBtn, canvasView.tool == MarkupCanvasView.Tool.HIDE)
    }

    drawBtn = toolChip(activity, "Draw") {
      canvasView.tool = MarkupCanvasView.Tool.DRAW
      syncToolButtons()
    }
    textBtn = toolChip(activity, "Text") {
      canvasView.tool = MarkupCanvasView.Tool.TEXT
      syncToolButtons()
    }
    hideBtn = toolChip(activity, "Hide") {
      canvasView.tool = MarkupCanvasView.Tool.HIDE
      syncToolButtons()
    }
    val undoBtn = secondaryButton(activity, "Undo") {
      canvasView.undo()
    }.apply {
      layoutParams = LinearLayout.LayoutParams(
        ViewGroup.LayoutParams.WRAP_CONTENT,
        dp(activity, 34)
      ).apply { marginStart = dp(activity, 8) }
    }

    syncToolButtons()
    toolBar.addView(drawBtn)
    toolBar.addView(textBtn)
    toolBar.addView(hideBtn)
    toolBar.addView(undoBtn)

    root.addView(topBar)
    root.addView(canvasView)
    root.addView(toolBar)

    dialog.setContentView(root)
    dialog.setOnDismissListener { activeDialog = null }
    activeDialog = dialog
    dialog.show()
  }

  private fun showTextLabelPrompt(activity: Activity, onConfirm: (String) -> Unit) {
    val dialog = Dialog(activity)
    dialog.requestWindowFeature(Window.FEATURE_NO_TITLE)
    dialog.window?.setBackgroundDrawable(ColorDrawable(COLOR_SCRIM))

    val card = LinearLayout(activity).apply {
      orientation = LinearLayout.VERTICAL
      setPadding(dp(activity, 16), dp(activity, 16), dp(activity, 16), dp(activity, 16))
      background = roundedRect(activity, COLOR_SURFACE, COLOR_BORDER, 8f)
      layoutParams = LinearLayout.LayoutParams(dp(activity, 300), ViewGroup.LayoutParams.WRAP_CONTENT)
    }

    val title = TextView(activity).apply {
      text = "Add label"
      setTextColor(COLOR_INK)
      textSize = 15f
      paint.isFakeBoldText = true
    }

    val input = EditText(activity).apply {
      hint = "Label text"
      setTextColor(COLOR_INK)
      setHintTextColor(COLOR_MUTED)
      setPadding(dp(activity, 10), dp(activity, 8), dp(activity, 10), dp(activity, 8))
      background = roundedRect(activity, COLOR_RAISED, COLOR_BORDER, 6f)
      layoutParams = LinearLayout.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        ViewGroup.LayoutParams.WRAP_CONTENT
      ).apply {
        topMargin = dp(activity, 10)
        bottomMargin = dp(activity, 14)
      }
    }

    val actions = LinearLayout(activity).apply {
      orientation = LinearLayout.HORIZONTAL
      gravity = Gravity.END
    }

    actions.addView(secondaryButton(activity, "Cancel") { dialog.dismiss() })
    actions.addView(primaryButton(activity, "Add") {
      onConfirm(input.text.toString())
      dialog.dismiss()
    }.apply {
      layoutParams = LinearLayout.LayoutParams(
        ViewGroup.LayoutParams.WRAP_CONTENT,
        dp(activity, 36)
      ).apply { marginStart = dp(activity, 8) }
    })

    card.addView(title)
    card.addView(input)
    card.addView(actions)
    dialog.setContentView(card)
    dialog.show()
  }

  private fun showDetailsDialog(activity: Activity, annotated: Bitmap?) {
    val dialog = Dialog(activity)
    dialog.requestWindowFeature(Window.FEATURE_NO_TITLE)
    dialog.window?.setBackgroundDrawable(ColorDrawable(COLOR_SCRIM))

    var includeVersion = true
    var includeOs = true
    var includeDevice = true
    var includeScreen = true
    var includeLogs = true

    val scroll = ScrollView(activity).apply {
      layoutParams = ViewGroup.LayoutParams(dp(activity, 340), ViewGroup.LayoutParams.WRAP_CONTENT)
    }

    val card = LinearLayout(activity).apply {
      orientation = LinearLayout.VERTICAL
      setPadding(dp(activity, 16), dp(activity, 16), dp(activity, 16), dp(activity, 16))
      background = roundedRect(activity, COLOR_SURFACE, COLOR_BORDER, 8f)
    }

    val title = TextView(activity).apply {
      text = "Problem details"
      setTextColor(COLOR_INK)
      textSize = 15f
      paint.isFakeBoldText = true
    }

    val noteInput = EditText(activity).apply {
      hint = "Describe what happened"
      minLines = 3
      gravity = Gravity.TOP or Gravity.START
      setTextColor(COLOR_INK)
      setHintTextColor(COLOR_MUTED)
      setPadding(dp(activity, 10), dp(activity, 8), dp(activity, 10), dp(activity, 8))
      background = roundedRect(activity, COLOR_RAISED, COLOR_BORDER, 6f)
      layoutParams = LinearLayout.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        ViewGroup.LayoutParams.WRAP_CONTENT
      ).apply {
        topMargin = dp(activity, 10)
        bottomMargin = dp(activity, 12)
      }
    }

    val chipsLabel = TextView(activity).apply {
      text = "INCLUDED DIAGNOSTICS"
      setTextColor(COLOR_MUTED)
      textSize = 11.5f
      paint.isFakeBoldText = true
      setPadding(0, 0, 0, dp(activity, 8))
    }

    val chipsRow1 = LinearLayout(activity).apply {
      orientation = LinearLayout.HORIZONTAL
    }
    val chipsRow2 = LinearLayout(activity).apply {
      orientation = LinearLayout.HORIZONTAL
      setPadding(0, dp(activity, 6), 0, dp(activity, 16))
    }

    chipsRow1.addView(toggleChip(activity, "App version", includeVersion) { includeVersion = it })
    chipsRow1.addView(toggleChip(activity, "OS & API", includeOs) { includeOs = it })
    chipsRow1.addView(toggleChip(activity, "Device", includeDevice) { includeDevice = it })
    chipsRow2.addView(toggleChip(activity, "Screen", includeScreen) { includeScreen = it })
    chipsRow2.addView(toggleChip(activity, "Redacted logs", includeLogs) { includeLogs = it })

    val actions = LinearLayout(activity).apply {
      orientation = LinearLayout.HORIZONTAL
      gravity = Gravity.END
    }

    val cancelBtn = secondaryButton(activity, "Cancel") {
      dialog.dismiss()
      annotated?.recycle()
    }
    val shareBtn = primaryButton(activity, "Share report") {
      val note = noteInput.text.toString().trim()
      val diagnostics = DiagnosticsLog.collectSummary(
        activity,
        includeVersion = includeVersion,
        includeOs = includeOs,
        includeDevice = includeDevice,
        includeScreen = includeScreen,
        includeLogs = includeLogs
      )
      val zipFile = buildReportZip(activity, annotated, note, diagnostics)
      dialog.dismiss()
      annotated?.recycle()
      if (zipFile != null) {
        shareReportZip(activity, zipFile)
      }
    }.apply {
      layoutParams = LinearLayout.LayoutParams(
        ViewGroup.LayoutParams.WRAP_CONTENT,
        dp(activity, 36)
      ).apply { marginStart = dp(activity, 8) }
    }

    actions.addView(cancelBtn)
    actions.addView(shareBtn)
    card.addView(title)
    card.addView(noteInput)
    card.addView(chipsLabel)
    card.addView(chipsRow1)
    card.addView(chipsRow2)
    card.addView(actions)
    scroll.addView(card)

    dialog.setContentView(scroll)
    dialog.setOnDismissListener { activeDialog = null }
    activeDialog = dialog
    dialog.show()
  }

  private fun buildReportZip(
    context: Context,
    screenshot: Bitmap?,
    note: String,
    diagnostics: String,
  ): File? {
    val dir = File(context.applicationContext.cacheDir, REPORTS_DIR)
    dir.mkdirs()
    pruneOldReports(dir)
    val target = File(dir, "watchit-report-${System.currentTimeMillis()}.zip")
    return try {
      ZipOutputStream(FileOutputStream(target)).use { zip ->
        if (note.isNotBlank()) {
          zip.putNextEntry(ZipEntry("note.txt"))
          zip.write(DiagnosticsLog.redact(note).toByteArray(Charsets.UTF_8))
          zip.closeEntry()
        }
        if (diagnostics.isNotBlank()) {
          zip.putNextEntry(ZipEntry("diagnostics.txt"))
          zip.write(DiagnosticsLog.redact(diagnostics).toByteArray(Charsets.UTF_8))
          zip.closeEntry()
        }
        if (screenshot != null) {
          val png = ByteArrayOutputStream()
          screenshot.compress(Bitmap.CompressFormat.PNG, 100, png)
          zip.putNextEntry(ZipEntry("screenshot.png"))
          zip.write(png.toByteArray())
          zip.closeEntry()
        }
      }
      target
    } catch (_: Exception) {
      target.delete()
      null
    }
  }

  private fun pruneOldReports(dir: File) {
    val files = dir.listFiles { file -> file.isFile && file.name.endsWith(".zip") } ?: return
    if (files.size < MAX_KEPT_REPORTS) return
    files.sortByDescending { it.lastModified() }
    for (i in (MAX_KEPT_REPORTS - 1) until files.size) {
      files[i].delete()
    }
  }

  private fun shareReportZip(activity: Activity, zipFile: File) {
    val authority = "${activity.packageName}.fileprovider"
    val uri = FileProvider.getUriForFile(activity, authority, zipFile)
    val intent = Intent(Intent.ACTION_SEND).apply {
      type = "application/zip"
      putExtra(Intent.EXTRA_STREAM, uri)
      putExtra(Intent.EXTRA_SUBJECT, "Watchit Problem Report")
      addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }
    try {
      activity.startActivity(Intent.createChooser(intent, "Share problem report"))
    } catch (_: Exception) {
    }
  }

  private fun primaryButton(context: Context, label: String, onClick: () -> Unit): Button =
    Button(context).apply {
      text = label
      isAllCaps = false
      textSize = 13.5f
      setTextColor(COLOR_PAGE)
      background = roundedRect(context, COLOR_INK, Color.TRANSPARENT, 6f)
      elevation = 0f
      stateListAnimator = null
      setPadding(dp(context, 14), 0, dp(context, 14), 0)
      layoutParams = LinearLayout.LayoutParams(
        ViewGroup.LayoutParams.WRAP_CONTENT,
        dp(context, 36)
      )
      setOnClickListener { onClick() }
    }

  private fun secondaryButton(context: Context, label: String, onClick: () -> Unit): Button =
    Button(context).apply {
      text = label
      isAllCaps = false
      textSize = 13.5f
      setTextColor(COLOR_INK)
      background = roundedRect(context, COLOR_RAISED, COLOR_BORDER, 6f)
      elevation = 0f
      stateListAnimator = null
      setPadding(dp(context, 12), 0, dp(context, 12), 0)
      layoutParams = LinearLayout.LayoutParams(
        ViewGroup.LayoutParams.WRAP_CONTENT,
        dp(context, 36)
      )
      setOnClickListener { onClick() }
    }

  private fun toolChip(context: Context, label: String, onClick: () -> Unit): Button =
    Button(context).apply {
      text = label
      isAllCaps = false
      textSize = 13f
      elevation = 0f
      stateListAnimator = null
      setPadding(dp(context, 12), 0, dp(context, 12), 0)
      layoutParams = LinearLayout.LayoutParams(
        ViewGroup.LayoutParams.WRAP_CONTENT,
        dp(context, 34)
      ).apply { marginEnd = dp(context, 6) }
      setOnClickListener { onClick() }
    }

  private fun styleToolChip(context: Context, button: Button, selected: Boolean) {
    button.setTextColor(if (selected) COLOR_PAGE else COLOR_INK)
    button.background = roundedRect(
      context,
      if (selected) COLOR_INK else COLOR_RAISED,
      if (selected) Color.TRANSPARENT else COLOR_BORDER,
      6f
    )
  }

  private fun toggleChip(
    context: Context,
    label: String,
    initial: Boolean,
    onToggle: (Boolean) -> Unit,
  ): Button {
    var checked = initial
    val button = Button(context).apply {
      text = label
      isAllCaps = false
      textSize = 12f
      elevation = 0f
      stateListAnimator = null
      setPadding(dp(context, 10), 0, dp(context, 10), 0)
      layoutParams = LinearLayout.LayoutParams(
        ViewGroup.LayoutParams.WRAP_CONTENT,
        dp(context, 32)
      ).apply { marginEnd = dp(context, 6) }
    }
    fun render() {
      button.setTextColor(if (checked) COLOR_INK else COLOR_MUTED)
      button.background = roundedRect(
        context,
        if (checked) COLOR_SELECTED else COLOR_RAISED,
        COLOR_BORDER,
        6f
      )
    }
    render()
    button.setOnClickListener {
      checked = !checked
      render()
      onToggle(checked)
    }
    return button
  }

  private fun roundedRect(context: Context, fill: Int, stroke: Int, radiusDp: Float): GradientDrawable =
    GradientDrawable().apply {
      shape = GradientDrawable.RECTANGLE
      cornerRadius = dp(context, radiusDp.toInt()).toFloat()
      setColor(fill)
      if (stroke != Color.TRANSPARENT) {
        setStroke(dp(context, 1), stroke)
      }
    }

  private fun dp(context: Context, value: Int): Int =
    (value * context.resources.displayMetrics.density).toInt().coerceAtLeast(1)
}
