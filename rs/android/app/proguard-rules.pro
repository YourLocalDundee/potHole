# libpothole.so calls into nothing on the Kotlin side, but finds Core's native methods by name.
-keep class com.pothole.app.Core { native <methods>; }
# Rust calls Roads.Caller.call(action, json) by name for routing on the phone (Core.useLocalRoads).
-keep class com.pothole.app.Roads$Caller { public java.lang.String call(java.lang.String, java.lang.String); }
# valhalla-mobile reaches its own classes from native code and reads its config through Moshi.
-keep class com.valhalla.** { *; }
