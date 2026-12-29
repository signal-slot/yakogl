precision highp float;
varying highp vec4 v_h;
vec4 c;
void f() { for (;;) { c.x = 3.0 - c.x; break; } for (;;) { c.z = c.x + 1.0; break; } }
void main() {
    c = vec4(0.25);
    if (v_h.x < 0.5) {
        f();
        c.x = c.x * 0.5;
    }
    gl_FragColor = c;
}
