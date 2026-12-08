package app.watchit.mobile

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PointF
import android.graphics.RectF
import android.view.MotionEvent
import android.view.View
import kotlin.math.max
import kotlin.math.min

class MarkupCanvasView(
  context: Context,
  private val source: Bitmap,
  private val onRequestTextLabel: (Float, Float) -> Unit,
) : View(context) {
  enum class Tool { DRAW, TEXT, HIDE }

  private sealed class Op {
    data class Stroke(val points: MutableList<PointF>) : Op()
    data class Redact(val rect: RectF) : Op()
    data class Label(val x: Float, val y: Float, val text: String, val darkBg: Boolean) : Op()
  }

  var tool: Tool = Tool.DRAW

  private val ops = ArrayList<Op>()
  private var activeStroke: Op.Stroke? = null
  private var activeRedactStart: PointF? = null
  private var activeRedactRect: RectF? = null
  private val imageRect = RectF()

  private val strokeBorderPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
    color = Color.parseColor("#141414")
    style = Paint.Style.STROKE
    strokeWidth = 9f
    strokeCap = Paint.Cap.ROUND
    strokeJoin = Paint.Join.ROUND
  }

  private val strokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
    color = Color.parseColor("#F2F2F2")
    style = Paint.Style.STROKE
    strokeWidth = 5f
    strokeCap = Paint.Cap.ROUND
    strokeJoin = Paint.Join.ROUND
  }

  private val redactPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
    color = Color.parseColor("#141414")
    style = Paint.Style.FILL
  }

  private val labelBgPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
    style = Paint.Style.FILL
  }

  private val labelTextPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
    textSize = 36f
    isFakeBoldText = true
  }

  fun addTextLabel(nx: Float, ny: Float, text: String) {
    val trimmed = text.trim()
    if (trimmed.isEmpty()) return
    val darkBg = isLightRegion(nx, ny)
    ops.add(Op.Label(nx, ny, trimmed, darkBg))
    invalidate()
  }

  fun undo(): Boolean {
    if (ops.isEmpty()) return false
    ops.removeAt(ops.lastIndex)
    invalidate()
    return true
  }

  fun renderAnnotatedBitmap(): Bitmap {
    val out = source.copy(Bitmap.Config.ARGB_8888, true)
    val canvas = Canvas(out)
    val bounds = RectF(0f, 0f, out.width.toFloat(), out.height.toFloat())
    val scale = (out.width / 1080f).coerceIn(0.75f, 2.5f)
    drawOperations(canvas, bounds, scale)
    return out
  }

  override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
    super.onSizeChanged(w, h, oldw, oldh)
    computeImageRect(w.toFloat(), h.toFloat())
  }

  override fun onDraw(canvas: Canvas) {
    super.onDraw(canvas)
    canvas.drawColor(Color.parseColor("#141414"))
    if (imageRect.isEmpty) {
      computeImageRect(width.toFloat(), height.toFloat())
    }
    canvas.drawBitmap(source, null, imageRect, null)
    val scale = (imageRect.width() / 1080f).coerceIn(0.6f, 2f)
    drawOperations(canvas, imageRect, scale)
    activeRedactRect?.let { rect ->
      canvas.drawRect(toCanvasRect(rect, imageRect), redactPaint)
    }
  }

  override fun onTouchEvent(event: MotionEvent): Boolean {
    if (imageRect.isEmpty) return false
    val nx = ((event.x - imageRect.left) / imageRect.width()).coerceIn(0f, 1f)
    val ny = ((event.y - imageRect.top) / imageRect.height()).coerceIn(0f, 1f)
    when (tool) {
      Tool.DRAW -> handleDrawTouch(event.actionMasked, nx, ny)
      Tool.HIDE -> handleHideTouch(event.actionMasked, nx, ny)
      Tool.TEXT -> if (event.actionMasked == MotionEvent.ACTION_UP) {
        onRequestTextLabel(nx, ny)
      }
    }
    return true
  }

  private fun handleDrawTouch(action: Int, nx: Float, ny: Float) {
    when (action) {
      MotionEvent.ACTION_DOWN -> {
        val stroke = Op.Stroke(mutableListOf(PointF(nx, ny)))
        activeStroke = stroke
        ops.add(stroke)
        invalidate()
      }
      MotionEvent.ACTION_MOVE -> {
        activeStroke?.points?.add(PointF(nx, ny))
        invalidate()
      }
      MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
        activeStroke = null
      }
    }
  }

  private fun handleHideTouch(action: Int, nx: Float, ny: Float) {
    when (action) {
      MotionEvent.ACTION_DOWN -> {
        activeRedactStart = PointF(nx, ny)
        activeRedactRect = RectF(nx, ny, nx, ny)
        invalidate()
      }
      MotionEvent.ACTION_MOVE -> {
        val start = activeRedactStart ?: return
        activeRedactRect = RectF(
          min(start.x, nx),
          min(start.y, ny),
          max(start.x, nx),
          max(start.y, ny)
        )
        invalidate()
      }
      MotionEvent.ACTION_UP -> {
        val rect = activeRedactRect
        if (rect != null && rect.width() > 0.01f && rect.height() > 0.01f) {
          ops.add(Op.Redact(RectF(rect)))
        }
        activeRedactStart = null
        activeRedactRect = null
        invalidate()
      }
      MotionEvent.ACTION_CANCEL -> {
        activeRedactStart = null
        activeRedactRect = null
        invalidate()
      }
    }
  }

  private fun drawOperations(canvas: Canvas, bounds: RectF, scale: Float) {
    strokeBorderPaint.strokeWidth = 9f * scale
    strokePaint.strokeWidth = 5f * scale
    labelTextPaint.textSize = 34f * scale
    for (op in ops) {
      when (op) {
        is Op.Stroke -> drawStroke(canvas, bounds, op)
        is Op.Redact -> canvas.drawRect(toCanvasRect(op.rect, bounds), redactPaint)
        is Op.Label -> drawLabel(canvas, bounds, op, scale)
      }
    }
  }

  private fun drawStroke(canvas: Canvas, bounds: RectF, op: Op.Stroke) {
    if (op.points.isEmpty()) return
    val path = Path()
    val first = op.points[0]
    path.moveTo(bounds.left + first.x * bounds.width(), bounds.top + first.y * bounds.height())
    for (i in 1 until op.points.size) {
      val pt = op.points[i]
      path.lineTo(bounds.left + pt.x * bounds.width(), bounds.top + pt.y * bounds.height())
    }
    canvas.drawPath(path, strokeBorderPaint)
    canvas.drawPath(path, strokePaint)
  }

  private fun drawLabel(canvas: Canvas, bounds: RectF, op: Op.Label, scale: Float) {
    val cx = bounds.left + op.x * bounds.width()
    val cy = bounds.top + op.y * bounds.height()
    val padX = 14f * scale
    val padY = 8f * scale
    val textW = labelTextPaint.measureText(op.text)
    val fm = labelTextPaint.fontMetrics
    val textH = fm.descent - fm.ascent
    val halfW = textW / 2f + padX
    val halfH = textH / 2f + padY
    val clampedCx = cx.coerceIn(bounds.left + halfW, bounds.right - halfW)
    val clampedCy = cy.coerceIn(bounds.top + halfH, bounds.bottom - halfH)
    val box = RectF(clampedCx - halfW, clampedCy - halfH, clampedCx + halfW, clampedCy + halfH)
    labelBgPaint.color = if (op.darkBg) Color.parseColor("#141414") else Color.parseColor("#F2F2F2")
    labelTextPaint.color = if (op.darkBg) Color.parseColor("#F2F2F2") else Color.parseColor("#141414")
    val radius = 6f * scale
    canvas.drawRoundRect(box, radius, radius, labelBgPaint)
    val baseline = clampedCy - (fm.ascent + fm.descent) / 2f
    canvas.drawText(op.text, clampedCx - textW / 2f, baseline, labelTextPaint)
  }

  private fun toCanvasRect(norm: RectF, bounds: RectF): RectF = RectF(
    bounds.left + norm.left * bounds.width(),
    bounds.top + norm.top * bounds.height(),
    bounds.left + norm.right * bounds.width(),
    bounds.top + norm.bottom * bounds.height()
  )

  private fun computeImageRect(viewW: Float, viewH: Float) {
    if (viewW <= 0f || viewH <= 0f || source.width <= 0 || source.height <= 0) return
    val scale = min(viewW / source.width, viewH / source.height)
    val drawW = source.width * scale
    val drawH = source.height * scale
    val left = (viewW - drawW) / 2f
    val top = (viewH - drawH) / 2f
    imageRect.set(left, top, left + drawW, top + drawH)
  }

  private fun isLightRegion(nx: Float, ny: Float): Boolean {
    val px = (nx * (source.width - 1)).toInt().coerceIn(0, source.width - 1)
    val py = (ny * (source.height - 1)).toInt().coerceIn(0, source.height - 1)
    val pixel = source.getPixel(px, py)
    val luminance = 0.299 * Color.red(pixel) + 0.587 * Color.green(pixel) + 0.114 * Color.blue(pixel)
    return luminance > 128.0
  }
}
