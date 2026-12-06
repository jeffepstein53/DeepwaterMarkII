# Add project specific ProGuard rules here.
# You can control the set of applied configuration files using the
# proguardFiles setting in build.gradle.
#
# For more details, see
#   http://developer.android.com/guide/developing/tools/proguard.html

# If your project uses WebView with JS, uncomment the following
# and specify the fully qualified class name to the JavaScript interface
# class:
#-keepclassmembers class fqcn.of.javascript.interface.for.webview {
#   public *;
#}

# Uncomment this to preserve the line number information for
# debugging stack traces.
#-keepattributes SourceFile,LineNumberTable

# If you keep the line number information, uncomment this to
# hide the original source file name.
#-renamesourcefileattribute SourceFile
# rustls-platform-verifier: reached from Rust through JNI only (Proguard cannot see it)
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }
# Deepwater's own plugin, loaded by name from Rust (src-tauri/src/lib.rs)
-keep class com.deepwater_terminal.Deepwater.DeepwaterPlugin { *; }
# the background daemon's job: created by WorkManager by name, its native method bound by name (src-tauri/src/lib.rs)
-keep class com.deepwater_terminal.Deepwater.RefreshWorker { *; }
