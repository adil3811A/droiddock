package dev.droiddock;

import android.content.Context;
import android.content.ContextWrapper;
import android.location.Location;
import android.location.LocationManager;
import android.os.IBinder;
import android.os.Looper;
import android.os.SystemClock;
import java.lang.reflect.Constructor;
import java.lang.reflect.InvocationTargetException;
import java.util.ArrayList;
import java.util.List;

/**
 * Sets the location on Android 11, which has no command for it. DroidDock
 * runs this on the phone through adb, and nothing is installed. It says "ok"
 * and then repeats the location each second until DroidDock stops listening.
 * With "clear" it gives the real location back.
 */
public final class SetLocation {
  private static final String[] PROVIDERS = {"gps", "network", "fused"};

  public static void main(String[] arguments) {
    try {
      if (arguments[0].equals("clear")) {
        clear(manager());
        System.exit(0);
      }
      run(Double.parseDouble(arguments[0]), Double.parseDouble(arguments[1]));
    } catch (Throwable error) {
      Throwable cause = error instanceof InvocationTargetException ? error.getCause() : error;
      System.out.println("error " + cause);
    }
    System.exit(0);
  }

  private static void run(double latitude, double longitude) throws Exception {
    LocationManager manager = manager();
    List<String> mine = new ArrayList<>();
    try {
      for (String name : PROVIDERS) {
        try {
          manager.addTestProvider(name, false, false, false, false, true, true, true, 1, 1);
          manager.setTestProviderEnabled(name, true);
          mine.add(name);
        } catch (SecurityException error) {
          throw error;
        } catch (RuntimeException error) {
          if (name.equals("gps")) throw error; // the others are a bonus
        }
      }
      do {
        for (String name : mine) {
          Location at = new Location(name);
          at.setLatitude(latitude);
          at.setLongitude(longitude);
          at.setAccuracy(5);
          at.setTime(System.currentTimeMillis());
          at.setElapsedRealtimeNanos(SystemClock.elapsedRealtimeNanos());
          manager.setTestProviderLocation(name, at);
        }
        System.out.println("ok");
        Thread.sleep(1000);
      } while (!System.out.checkError());
    } finally {
      clear(manager);
    }
  }

  private static void clear(LocationManager manager) {
    for (String name : PROVIDERS) {
      try {
        manager.removeTestProvider(name);
      } catch (RuntimeException error) {
        // It was not set.
      }
    }
  }

  /** The location service, asked in the name of Android's own shell. */
  private static LocationManager manager() throws Exception {
    Looper.prepareMainLooper();
    Class<?> threads = Class.forName("android.app.ActivityThread");
    Constructor<?> make = threads.getDeclaredConstructor();
    make.setAccessible(true);
    Object thread = make.newInstance();
    Context system = (Context) threads.getDeclaredMethod("getSystemContext").invoke(thread);
    Context shell = new ShellContext(system);
    IBinder binder =
        (IBinder) Class.forName("android.os.ServiceManager").getMethod("getService", String.class).invoke(null, "location");
    Object service =
        Class.forName("android.location.ILocationManager$Stub").getMethod("asInterface", IBinder.class).invoke(null, binder);
    for (Constructor<?> constructor : LocationManager.class.getDeclaredConstructors()) {
      if (constructor.getParameterTypes().length == 2) {
        constructor.setAccessible(true);
        return (LocationManager) constructor.newInstance(shell, service);
      }
    }
    throw new IllegalStateException("This phone's location service is different");
  }

  private static final class ShellContext extends ContextWrapper {
    ShellContext(Context base) {
      super(base);
    }

    @Override
    public String getPackageName() {
      return "com.android.shell";
    }

    // Newer than the Android version this is built against.
    public String getOpPackageName() {
      return "com.android.shell";
    }

    public String getAttributionTag() {
      return null;
    }

    @Override
    public Context getApplicationContext() {
      return this;
    }
  }
}
