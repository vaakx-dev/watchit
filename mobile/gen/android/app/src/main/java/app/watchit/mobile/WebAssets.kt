package app.watchit.mobile

import android.content.Context
import java.io.File
import java.io.FileOutputStream

object WebAssets {
  private const val ASSET_ROOT = "web"
  private const val STAMP_FILE = ".version"

  @JvmStatic
  fun extract(context: Context, targetDir: String) {
    val root = File(targetDir)
    val stamp = File(root, STAMP_FILE)
    val current = "${BuildConfig.VERSION_CODE}:${BuildConfig.VERSION_NAME}"
    if (stamp.exists() && stamp.readText() == current) {
      return
    }
    if (root.exists()) {
      root.deleteRecursively()
    }
    root.mkdirs()
    copyAssetTree(context, ASSET_ROOT, root)
    stamp.writeText(current)
  }

  private fun copyAssetTree(context: Context, assetPath: String, target: File) {
    val assets = context.assets
    val children = assets.list(assetPath)
    if (children.isNullOrEmpty()) {
      target.parentFile?.mkdirs()
      assets.open(assetPath).use { input ->
        FileOutputStream(target).use { output ->
          input.copyTo(output)
        }
      }
      return
    }
    target.mkdirs()
    for (name in children) {
      copyAssetTree(context, "$assetPath/$name", File(target, name))
    }
  }
}
