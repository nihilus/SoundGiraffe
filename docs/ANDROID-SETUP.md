# Installing Android development tools

SoundGiraffe's Android app is a Kotlin + Jetpack Compose project (`android/`)
with Media3/ExoPlayer, Android Auto (`androidx.car.app`) and LAN sync.

## What to install

1. **JDK 17** (required by Android Gradle Plugin 8.x). Check `java -version`.
   On Ubuntu: `sudo apt-get install -y openjdk-17-jdk`.
2. **Android Studio** (Ladybug or newer) — easiest route, includes the SDK
   manager, emulator and JDK. Alternatively install the standalone
   [Android command-line tools](https://developer.android.com/studio#command-line-tools-only).
3. **Android SDK** components via SDK Manager:
   - Android SDK Platform 35 (API 35; compileSdk)
   - Android SDK Build-Tools 35.0.0 or newer
   - Android SDK Platform-Tools (`adb`)
   - Android SDK Tools / Command-line Tools
   - Android Emulator + a system image (API 30+ with Google APIs) for testing
4. **Android Auto** testing (optional for building, needed to run the car UI):
   - Android Auto app on a phone, or the **Android Auto Desktop Head Unit (DHU)**
     from Android SDK extras, plus `adb` forwarding.
   - Enable Developer Options → "Unknown sources" in Android Auto settings.
5. **Gradle** — the project uses the Gradle wrapper (`gradlew`), so no system
   Gradle is needed; set `ANDROID_HOME` and `ANDROID_SDK_ROOT` to the SDK path.

Environment variables (add to `~/.bashrc` or `~/.profile`):

```sh
export ANDROID_HOME="$HOME/Android/Sdk"
export ANDROID_SDK_ROOT="$ANDROID_HOME"
export PATH="$ANDROID_HOME/cmdline-tools/latest/bin:$ANDROID_HOME/platform-tools:$PATH"
```

Accept licences and build the APK:

```sh
yes | sdkmanager --licenses
cd android
./gradlew assembleDebug
# APK: android/app/build/outputs/apk/debug/app-debug.apk
./gradlew installDebug   # with a device/emulator connected
```

On this host today, the Android SDK is installed at
`/home/markus/Android/Sdk` (Platform 35, Build-Tools 34.0.0 and 35.0.0,
Platform-Tools, command-line tools and an API 35 Google APIs x86_64 system
image), and JDK 17 is installed at `/home/markus/jdk-17`. The default `java`
is still OpenJDK 25 and the system `gradle` is still 4.4.1, but the project
uses its Gradle 8.9 wrapper; build with JDK 17 and the local SDK:

```sh
export JAVA_HOME=/home/markus/jdk-17
export ANDROID_HOME=/home/markus/Android/Sdk
export ANDROID_SDK_ROOT="$ANDROID_HOME"
export PATH="$ANDROID_HOME/cmdline-tools/latest/bin:$ANDROID_HOME/platform-tools:$JAVA_HOME/bin:$PATH"
cd android
./gradlew assembleDebug
```

`android/local.properties` already points `sdk.dir` at
`/home/markus/Android/Sdk`.
