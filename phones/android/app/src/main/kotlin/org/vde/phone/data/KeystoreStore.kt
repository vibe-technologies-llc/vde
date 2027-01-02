package org.vde.phone.data

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.io.File
import java.security.KeyStore
import java.util.Arrays
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import vde.bridge.PhoneStore
import vde.bridge.StoreException

class KeystoreStore(context: Context) : PhoneStore {
    private val sealedFile = File(context.filesDir, FILE_NAME)
    private val atomicFile = AtomicSealedFile(sealedFile)
    private val lock = Any()

    override fun load(): ByteArray? =
        synchronized(lock) {
            val raw =
                try {
                    atomicFile.readBytesOrNull()
                } catch (_: Exception) {
                    throw StoreException.Failed()
                } ?: return null

            try {
                if (raw.size < 3 || raw[0] != FORMAT_VERSION) {
                    throw StoreException.Failed()
                }

                val ivLength = raw[1].toInt() and 0xFF

                if (ivLength < 12 || raw.size <= 2 + ivLength) {
                    throw StoreException.Failed()
                }

                val iv = raw.copyOfRange(2, 2 + ivLength)
                val ciphertext = raw.copyOfRange(2 + ivLength, raw.size)
                val cipher = Cipher.getInstance(TRANSFORMATION)

                cipher.init(Cipher.DECRYPT_MODE, obtainSecretKey(), GCMParameterSpec(GCM_TAG_BITS, iv))
                cipher.doFinal(ciphertext)
            } catch (e: StoreException) {
                throw e
            } catch (_: Exception) {
                throw StoreException.Failed()
            }
        }

    override fun save(bytes: ByteArray) {
        synchronized(lock) {
            try {
                val cipher = Cipher.getInstance(TRANSFORMATION)

                cipher.init(Cipher.ENCRYPT_MODE, obtainSecretKey())

                val iv = cipher.iv
                val ciphertext = cipher.doFinal(bytes)
                val payload = ByteArray(2 + iv.size + ciphertext.size)

                payload[0] = FORMAT_VERSION
                payload[1] = iv.size.toByte()
                System.arraycopy(iv, 0, payload, 2, iv.size)
                System.arraycopy(ciphertext, 0, payload, 2 + iv.size, ciphertext.size)

                atomicFile.writeBytesAtomically(payload)
            } catch (_: Exception) {
                throw StoreException.Failed()
            } finally {
                Arrays.fill(bytes, 0.toByte())
            }
        }
    }

    fun hasSavedState(): Boolean = synchronized(lock) { atomicFile.existsNonEmpty() }

    fun setSealedStateAside() {
        synchronized(lock) {
            atomicFile.setAside()
        }
    }

    fun sealedFileForTesting(): File = sealedFile

    fun clearForTesting() {
        synchronized(lock) {
            atomicFile.delete()
        }
    }

    private fun obtainSecretKey(): SecretKey {
        val keyStore = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        val existing = keyStore.getKey(KEY_ALIAS, null) as? SecretKey

        if (existing != null) {
            return existing
        }

        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, ANDROID_KEYSTORE)
        val spec =
            KeyGenParameterSpec.Builder(
                KEY_ALIAS,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .setRandomizedEncryptionRequired(true)
                .build()

        generator.init(spec)
        return generator.generateKey()
    }

    companion object {
        private const val ANDROID_KEYSTORE = "AndroidKeyStore"
        private const val KEY_ALIAS = "vde_phone_state_key_v1"
        private const val FILE_NAME = "tether_state.sealed"
        private const val FORMAT_VERSION: Byte = 1
        private const val TRANSFORMATION = "AES/GCM/NoPadding"
        private const val GCM_TAG_BITS = 128
    }
}
