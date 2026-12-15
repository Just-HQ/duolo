package io.duolo.app

import io.duolo.app.core.Account
import io.duolo.app.core.AccountStore
import io.duolo.app.core.Db
import io.duolo.app.core.SecretStore
import io.duolo.app.core.Secrets
import io.duolo.app.core.WireJson
import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import kotlinx.serialization.encodeToString
import java.io.File
import java.security.KeyStore
import java.security.MessageDigest
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** 系统自带的 SQLite。 */
class AndroidDb private constructor(private val db: SQLiteDatabase) : Db {
    // SQLiteDatabase is safe to use from any thread; with WAL a read on another thread gets its own connection.
    override val concurrentReads = true

    override fun run(sql: String, vararg args: Any?) = db.execSQL(sql, args)

    override fun <T> query(sql: String, vararg args: Any?, map: (Db.Row) -> T): List<T> =
        db.rawQuery(sql, args.map { it?.toString() }.toTypedArray()).use { c ->
            val row = object : Db.Row {
                override fun long(i: Int) = c.getLong(i)
                override fun text(i: Int) = c.getString(i).orEmpty()
                override fun textOrNull(i: Int) = if (c.isNull(i)) null else c.getString(i)
            }
            buildList { while (c.moveToNext()) add(map(row)) }
        }

    override fun <T> transaction(body: () -> T): T {
        db.beginTransaction()
        try {
            return body().also { db.setTransactionSuccessful() }
        } finally {
            db.endTransaction()
        }
    }

    companion object {
        /** 打开数据库。坏了就挪到一边重新建：里面只是缓存，配对信息丢了重新扫码即可，不能让应用打不开。 */
        fun open(context: Context): AndroidDb {
            val file = File(context.noBackupFilesDir, "duolo.sqlite")
            return try {
                create(file)
            } catch (_: Exception) {
                for (suffix in listOf("", "-wal", "-shm", "-journal")) {
                    File(file.path + suffix).renameTo(File("${file.path}.damaged-${System.currentTimeMillis()}$suffix"))
                }
                // 内存数据库一定能打开：手机满了也能看到界面和错误。
                runCatching { create(file) }.getOrElse { AndroidDb(SQLiteDatabase.create(null)) }
            }
        }

        private fun create(file: File): AndroidDb {
            // 默认的处理是发现损坏就把文件删掉，这里要留着。
            val db = SQLiteDatabase.openDatabase(
                file.path, null, SQLiteDatabase.CREATE_IF_NECESSARY or SQLiteDatabase.ENABLE_WRITE_AHEAD_LOGGING,
            ) { broken -> broken.close() }
            db.rawQuery("select count(*) from sqlite_master", null).use { it.moveToFirst() }
            return AndroidDb(db)
        }
    }
}

/** 机密用系统密钥库里的密钥加密后存成文件。密钥出不了这台手机；文件不进备份。 */
class KeystoreSecrets(context: Context) : SecretStore {
    private val files = SealedFiles(context, "secrets")

    private fun name(computer: String) = computer.filter { it.isLetterOrDigit() || it == '-' }

    // One that can't be opened (another phone, a cleared keystore) is as good as none: pair again.
    override fun load(computer: String): Secrets? =
        files.read(name(computer))?.let { runCatching { WireJson.decodeFromString<Secrets>(it) }.getOrNull() }

    override fun save(secrets: Secrets, computer: String) = files.write(name(computer), WireJson.encodeToString(secrets))

    override fun remove(computer: String) = files.delete(name(computer))
}

/** The phone's accounts, one a server, sealed the same way. */
class KeystoreAccounts(context: Context) : AccountStore {
    private val files = SealedFiles(context, "accounts")

    private fun name(server: String) = MessageDigest.getInstance("SHA-256").digest(server.toByteArray()).joinToString("") { "%02x".format(it) }

    override fun load(server: String): Account? =
        files.read(name(server))?.let { runCatching { WireJson.decodeFromString<Account>(it) }.getOrNull() }

    override fun save(account: Account) = files.write(name(account.server), WireJson.encodeToString(account))

    override fun remove(server: String) = files.delete(name(server))
}

/** Files in a folder of their own, sealed with a key in the system keystore. The key never leaves this phone; the
 *  files aren't backed up. */
private class SealedFiles(context: Context, folder: String) {
    private val dir = File(context.noBackupFilesDir, folder).apply { mkdirs() }

    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply { init(spec) }.generateKey()
    }

    /** The text kept under [name]; null when there is none, or it can't be opened (another phone, a cleared keystore). */
    fun read(name: String): String? {
        val file = File(dir, name)
        if (!file.exists()) return null
        return runCatching {
            val data = file.readBytes()
            val cipher = Cipher.getInstance(TRANSFORM).apply { init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, data, 0, 12)) }
            cipher.doFinal(data, 12, data.size - 12).decodeToString()
        }.getOrNull()
    }

    fun write(name: String, text: String) {
        val cipher = Cipher.getInstance(TRANSFORM).apply { init(Cipher.ENCRYPT_MODE, key()) }
        val sealed = cipher.iv + cipher.doFinal(text.toByteArray())
        // Written aside and then renamed: power lost halfway leaves no half a file.
        val temp = File(dir, "$name.tmp")
        temp.outputStream().use {
            it.write(sealed)
            it.fd.sync()
        }
        if (!temp.renameTo(File(dir, name))) throw java.io.IOException("cannot save secrets")
    }

    fun delete(name: String) {
        File(dir, name).delete()
    }

    private companion object {
        const val ALIAS = "duolo.pairing"
        const val TRANSFORM = "AES/GCM/NoPadding"
    }
}
