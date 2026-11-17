package com.pothole.app

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.TextView
import java.util.Locale
import java.util.concurrent.Executors

/** Small layout helpers the screens share: framework Views only. */
object Ui {
    /** Rust's calls run here, off the screen's thread. */
    val work = Executors.newSingleThreadExecutor()

    fun Context.dp(x: Int) = (x * resources.displayMetrics.density).toInt()

    /** The phone is in dark mode (`PotHoleApp` keeps it current): the colors below follow it. */
    @Volatile var dark = false

    /** The old web app's colors (src/app/globals.css), and their dark-mode twins. */
    val NAV get() = if (dark) 0xff9fd8b3.toInt() else 0xff1f4d33.toInt()
    const val GREEN = 0xff2f7d4f.toInt()
    /** The header bar: dark green in both modes. */
    const val BAR = 0xff1f4d33.toInt()
    /** A price on a card: green, lighter in dark mode so it reads on the dark tints. */
    val PRICE get() = if (dark) 0xff8fe0aa.toInt() else GREEN
    val SOFT get() = if (dark) 0xff24332b.toInt() else 0xffe6f0e9.toInt()
    val LINE get() = if (dark) 0xff3a4640.toInt() else 0xffd5dbd7.toInt()
    val MUTED get() = if (dark) 0xffa3aea8.toInt() else 0xff5b6670.toInt()
    /** Cards, fields and the chosen tab: white, or a dark grey-green. */
    val SURFACE get() = if (dark) 0xff1b221e.toInt() else Color.WHITE

    fun isDark(context: Context) =
        context.resources.configuration.uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK == android.content.res.Configuration.UI_MODE_NIGHT_YES

    fun Context.rounded(fill: Int, stroke: Int = 0, radius: Int = 10) = android.graphics.drawable.GradientDrawable().apply {
        cornerRadius = dp(radius).toFloat()
        setColor(fill)
        if (stroke != 0) setStroke(dp(1), stroke)
    }

    fun Context.column(vararg views: View) = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        // The green header reaches up under the status bar; the rest keeps clear of the bars and the keyboard.
        // Side room for everything in the column, also what a screen adds later; the header cancels it to run edge to edge.
        setPadding(dp(SIDE), 0, dp(SIDE), 0)
        clipToPadding = false
        setOnApplyWindowInsetsListener { me, ins ->
            @Suppress("DEPRECATION")
            val top = ins.systemWindowInsetTop
            @Suppress("DEPRECATION")
            me.setPadding(dp(SIDE), 0, dp(SIDE), ins.systemWindowInsetBottom)
            val head = (me as LinearLayout).getChildAt(0)
            if (head?.tag == HEADER) head.setPadding(head.paddingLeft, top + dp(6), head.paddingRight, head.paddingBottom)
            else me.setPadding(dp(SIDE), top, dp(SIDE), me.paddingBottom)
            ins
        }
        for (v in views) addView(v, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply {
            if (v.tag == HEADER) setMargins(-dp(SIDE), 0, -dp(SIDE), dp(4)) else setMargins(0, dp(4), 0, 0)
        })
    }

    /** Views one under another inside a screen (no side room or insets of its own). */
    fun Context.stack(vararg views: View) = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        for (v in views) addView(v, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { setMargins(0, dp(4), 0, 0) })
    }

    /** Views side by side, evenly, with a small gap between them. */
    fun Context.row(vararg views: View) = LinearLayout(this).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = android.view.Gravity.CENTER_VERTICAL
        for (v in views) addView(v, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { setMargins(dp(3), dp(3), dp(3), dp(3)) })
    }

    /** A button: green and white when [primary], soft green otherwise. Compact, with no theme insets. */
    fun Context.button(label: String, primary: Boolean = false, onClick: () -> Unit) = Button(this, null, 0, android.R.style.Widget_DeviceDefault_Button_Borderless).apply {
        text = label
        isAllCaps = false
        textSize = 14f
        maxLines = 2
        minHeight = dp(40); minimumHeight = dp(40); minWidth = 0; minimumWidth = 0
        setPadding(dp(10), dp(6), dp(10), dp(6))
        setTextColor(if (primary) Color.WHITE else NAV)
        typeface = android.graphics.Typeface.DEFAULT_BOLD
        background = android.graphics.drawable.RippleDrawable(
            android.content.res.ColorStateList.valueOf(0x33000000), rounded(if (primary) GREEN else SOFT), null)
        stateListAnimator = null
        setOnClickListener { onClick() }
    }

    /** A checkbox drawn as a pill that turns green when on (filter chips). */
    fun Context.chip(box: android.widget.CheckBox) = box.apply {
        buttonDrawable = null
        textSize = 13f
        gravity = android.view.Gravity.CENTER
        setPadding(dp(12), dp(6), dp(12), dp(6))
        val paint = { on: Boolean ->
            background = rounded(if (on) GREEN else SOFT, radius = 16)
            setTextColor(if (on) Color.WHITE else NAV)
        }
        paint(isChecked)
        val was = this
        setOnCheckedChangeListener(null)
        tag = paint
        was
    }

    /** Chips side by side in a row that scrolls sideways. */
    fun Context.chips(boxes: List<android.widget.CheckBox>) = android.widget.HorizontalScrollView(this).apply {
        isHorizontalScrollBarEnabled = false
        addView(LinearLayout(this@chips).apply {
            for (b in boxes) addView(b, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { setMargins(0, dp(2), dp(6), dp(2)) })
        })
    }

    /** A text field in a light outlined box. */
    fun Context.field(hint: String, value: String = "", input: Int = android.text.InputType.TYPE_CLASS_TEXT) = android.widget.EditText(this).apply {
        this.hint = hint
        setText(value)
        inputType = input
        textSize = 15f
        isSingleLine = true
        background = rounded(SURFACE, LINE)
        setPadding(dp(10), dp(8), dp(10), dp(8))
    }

    /** Text; 16 and up is a section heading (bold, dark green, room above). */
    fun Context.text(s: String = "", size: Float = 14f) = TextView(this).apply {
        text = s
        textSize = size
        if (size >= 16f) {
            setTextColor(NAV)
            typeface = android.graphics.Typeface.DEFAULT_BOLD
            setPadding(0, dp(12), 0, dp(2))
        }
    }

    /** A list that takes the room left in a column. */
    fun LinearLayout.fill(view: View) = addView(view, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f).apply { setMargins(0, context.dp(4), 0, 0) })

    private const val HEADER = "header"
    /** The column's side room, in dp. */
    private const val SIDE = 10

    /** The green header: the screens, every one in view, the open one highlighted. */
    fun Activity.screens(): View {
        val bar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setBackgroundColor(BAR)
            setPadding(dp(4), dp(6), dp(4), dp(6))
            tag = HEADER
        }
        for ((label, screen) in listOf(
            "Search" to MainActivity::class.java, "Deals" to DealsActivity::class.java, "Cart" to CartActivity::class.java,
            "Trips" to TripsActivity::class.java, "Saved" to SavedActivity::class.java, "Reports" to ReportsActivity::class.java,
            "Settings" to SettingsActivity::class.java,
        )) {
            val here = this::class.java == screen
            bar.addView(TextView(this).apply {
                text = label
                gravity = android.view.Gravity.CENTER
                maxLines = 1
                setTextColor(if (here && !dark) NAV else Color.WHITE)
                typeface = android.graphics.Typeface.DEFAULT_BOLD
                setAutoSizeTextTypeUniformWithConfiguration(9, 14, 1, android.util.TypedValue.COMPLEX_UNIT_SP)
                setPadding(dp(2), dp(7), dp(2), dp(7)); height = dp(34)
                if (here) background = rounded(if (dark) GREEN else Color.WHITE, radius = 16)
                setOnClickListener {
                    if (!here) startActivity(Intent(this@screens, screen).addFlags(Intent.FLAG_ACTIVITY_REORDER_TO_FRONT))
                }
            }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { setMargins(dp(1), 0, dp(1), 0) })
        }
        return bar
    }

    fun money(x: Double) = if (x.isNaN()) "" else String.format(Locale.US, "$%.2f", x)

    fun date(ms: Long): String = if (ms == Long.MIN_VALUE) "" else java.text.DateFormat.getDateInstance().format(java.util.Date(ms))

    /** A list of lines; [tint] gives a line's background (0 for none). */
    class Lines(context: Context, private val tint: (Int) -> Int = { 0 }) :
        ArrayAdapter<String>(context, android.R.layout.simple_list_item_1, mutableListOf()) {
        override fun getView(position: Int, convertView: View?, parent: ViewGroup): View {
            val v = super.getView(position, convertView, parent) as TextView
            val line = getItem(position).orEmpty()
            // A line starting "# " is a section's title, drawn as a heading.
            val heading = line.startsWith("# ")
            if (heading) {
                v.text = line.removePrefix("# ")
                v.textSize = 16f
                v.setTextColor(NAV)
                v.typeface = android.graphics.Typeface.DEFAULT_BOLD
                v.setPadding(context.dp(4), context.dp(18), context.dp(12), context.dp(4))
            } else {
                v.textSize = 14f
                v.typeface = android.graphics.Typeface.DEFAULT
                v.setTextColor(context.obtainStyledAttributes(intArrayOf(android.R.attr.textColorPrimary)).run { getColor(0, Color.BLACK).also { recycle() } })
                v.setPadding(context.dp(12), context.dp(10), context.dp(12), context.dp(10))
            }
            v.setLineSpacing(0f, 1.1f)
            v.setBackgroundColor(tint(position))
            return v
        }
    }

    fun Context.list(adapter: ArrayAdapter<String>) = ListView(this).apply { this.adapter = adapter }

    /** Darker medical (blue) and recreational (green) tints, told apart while scrolling (Joseph, 2026-10-25); deeper
     *  ones in the dark theme, so the text stays readable. */
    fun Context.licenseTint(license: String): Int {
        // Dark when the theme's text is light, whatever the phone's night setting.
        val attrs = obtainStyledAttributes(intArrayOf(android.R.attr.textColorPrimary))
        val textColor = attrs.getColor(0, Color.BLACK)
        attrs.recycle()
        val dark = Color.luminance(textColor) > 0.5f
        return when (license) {
            "medical" -> if (dark) Color.rgb(30, 58, 112) else Color.rgb(0xcf, 0xe0, 0xfc)
            "recreational" -> if (dark) Color.rgb(24, 84, 48) else Color.rgb(0xc8, 0xeb, 0xd3)
            else -> 0
        }
    }
}
