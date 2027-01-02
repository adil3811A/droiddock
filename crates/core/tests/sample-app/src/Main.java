package dev.droiddock.sample;

import android.app.Activity;
import android.content.Context;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.graphics.Color;
import android.location.Location;
import android.location.LocationListener;
import android.location.LocationManager;
import android.os.Bundle;
import android.util.Log;
import android.view.Gravity;
import android.view.View;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;

/** A small app to test DroidDock with: it says what it sees in the logs. */
public class Main extends Activity implements LocationListener {
  static final String TAG = "Sample";

  @Override
  protected void onCreate(Bundle state) {
    super.onCreate(state);
    LinearLayout page = new LinearLayout(this);
    page.setOrientation(LinearLayout.VERTICAL);
    page.setBackgroundColor(Color.WHITE);
    page.setGravity(Gravity.CENTER);
    EditText text = new EditText(this) {
      @Override
      protected void onTextChanged(CharSequence now, int start, int before, int count) {
        Log.i(TAG, "Typed: " + now);
      }
    };
    text.setHint("Type here");
    page.addView(text, new LinearLayout.LayoutParams(-1, 0, 1));
    Button crash = new Button(this);
    crash.setText("Crash");
    crash.setOnClickListener((View v) -> {
      throw new IllegalStateException("The button was pressed");
    });
    page.addView(crash, new LinearLayout.LayoutParams(-1, 0, 1));
    setContentView(page);
    Log.i(TAG, "Ready");
  }

  @Override
  protected void onResume() {
    super.onResume();
    if (checkSelfPermission("android.permission.ACCESS_FINE_LOCATION") != PackageManager.PERMISSION_GRANTED) return;
    LocationManager manager = (LocationManager) getSystemService(Context.LOCATION_SERVICE);
    manager.requestLocationUpdates(LocationManager.GPS_PROVIDER, 500, 0, this);
  }

  @Override
  public void onLocationChanged(Location at) {
    Log.i(TAG, String.format(java.util.Locale.ROOT, "Location: %.4f, %.4f", at.getLatitude(), at.getLongitude()));
  }

  @Override
  public void onStatusChanged(String provider, int status, Bundle extras) {}

  @Override
  public void onProviderEnabled(String provider) {}

  @Override
  public void onProviderDisabled(String provider) {}

  @Override
  public void onConfigurationChanged(Configuration now) {
    super.onConfigurationChanged(now);
    Log.i(TAG, "Turned: " + (now.orientation == Configuration.ORIENTATION_LANDSCAPE ? "landscape" : "portrait"));
  }
}
