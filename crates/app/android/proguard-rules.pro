# Rust calls these through JNI by name; release builds shrink and rename everything else.
-keep class dev.dioxus.main.MainActivity { *; }
-keepclasseswithmembernames class * { native <methods>; }
