package app.pinmic;

import android.content.Context;
import android.content.SharedPreferences;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;
import java.security.KeyStore;
import java.util.Arrays;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/** Only the encrypted pairing material is stored in app preferences. */
final class TrustedPc {
    private static final String ALIAS="app.pinmic.trust.v2";
    private static final String STORE="AndroidKeyStore";
    private static final String MODE="AES/GCM/NoPadding";
    private static SharedPreferences prefs(Context c){return c.getSharedPreferences("local",0);}
    static boolean saved(Context c){return prefs(c).contains("trusted");}
    static boolean auto(Context c){return prefs(c).getBoolean("auto",true);}
    static void auto(Context c,boolean enabled){prefs(c).edit().putBoolean("auto",enabled).apply();}
    private static KeyStore keys() throws Exception{
        KeyStore k=KeyStore.getInstance(STORE);k.load(null);return k;
    }
    private static SecretKey key(boolean create) throws Exception{
        KeyStore k=keys();
        if(k.containsAlias(ALIAS))return (SecretKey)k.getKey(ALIAS,null);
        if(!create)throw new IllegalStateException("Pairing key unavailable");
        KeyGenerator g=KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES,STORE);
        g.init(new KeyGenParameterSpec.Builder(ALIAS,KeyProperties.PURPOSE_ENCRYPT|KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).setKeySize(256).build());
        return g.generateKey();
    }
    static byte[] read(Context c) throws Exception{
        byte[] bytes=Base64.decode(prefs(c).getString("trusted",""),Base64.NO_WRAP);
        if(bytes.length!=60)throw new IllegalStateException();
        Cipher cipher=Cipher.getInstance(MODE);
        cipher.init(Cipher.DECRYPT_MODE,key(false),new GCMParameterSpec(128,bytes,0,12));
        return cipher.doFinal(bytes,12,bytes.length-12);
    }
    static boolean save(Context c,byte[] data) throws Exception{
        if(data.length!=32)throw new IllegalArgumentException();
        Cipher cipher=Cipher.getInstance(MODE);
        cipher.init(Cipher.ENCRYPT_MODE,key(true));
        byte[] iv=cipher.getIV();
        if(iv.length!=12)throw new IllegalStateException();
        byte[] encrypted=cipher.doFinal(data);
        byte[] bytes=Arrays.copyOf(iv,iv.length+encrypted.length);
        System.arraycopy(encrypted,0,bytes,iv.length,encrypted.length);
        return prefs(c).edit().putString("trusted",Base64.encodeToString(bytes,Base64.NO_WRAP)).commit();
    }
    static void forget(Context c){
        prefs(c).edit().remove("trusted").apply();
        try{keys().deleteEntry(ALIAS);}catch(Exception ignored){}
    }
    private TrustedPc(){}
}