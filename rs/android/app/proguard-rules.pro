# libpothole.so calls into nothing on the Kotlin side, but finds Core's native methods by name.
-keep class com.pothole.app.Core { native <methods>; }
