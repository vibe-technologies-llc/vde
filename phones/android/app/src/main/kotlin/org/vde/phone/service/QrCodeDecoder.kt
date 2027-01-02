package org.vde.phone.service

import android.graphics.Bitmap
import androidx.camera.core.ImageProxy
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.MultiFormatReader
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.RGBLuminanceSource
import com.google.zxing.common.GlobalHistogramBinarizer
import com.google.zxing.common.HybridBinarizer

class QrCodeDecoder {
    private val reader =
        MultiFormatReader().apply {
            setHints(
                mapOf(
                    DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE),
                    DecodeHintType.TRY_HARDER to true,
                ),
            )
        }

    fun decodeImageProxy(image: ImageProxy): String? {
        val plane = image.planes.firstOrNull() ?: return null
        val buffer = plane.buffer
        val data = ByteArray(buffer.remaining())

        buffer.get(data)
        return decodeLuminance(data, plane.rowStride, image.width, image.height)
    }

    fun decodeLuminance(data: ByteArray, rowStride: Int, width: Int, height: Int): String? {
        val source = PlanarYUVLuminanceSource(data, rowStride, height, 0, 0, width, height, false)

        return decodeSource(source)
    }

    fun decodeBitmap(bitmap: Bitmap): String? {
        val width = bitmap.width
        val height = bitmap.height
        val pixels = IntArray(width * height)

        bitmap.getPixels(pixels, 0, width, 0, 0, width, height)
        val source = RGBLuminanceSource(width, height, pixels)

        return decodeSource(source)
    }

    private fun decodeSource(source: com.google.zxing.LuminanceSource): String? {
        val hybrid =
            runCatching {
                reader.decodeWithState(BinaryBitmap(HybridBinarizer(source))).text
            }.also {
                reader.reset()
            }.getOrNull()

        if (hybrid != null) {
            return hybrid
        }

        return runCatching {
            reader.decodeWithState(BinaryBitmap(GlobalHistogramBinarizer(source))).text
        }.also {
            reader.reset()
        }.getOrNull()
    }
}
