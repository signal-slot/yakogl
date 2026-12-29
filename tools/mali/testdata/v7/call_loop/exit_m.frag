precision mediump float;
varying highp vec4 v_h;
vec4 c;
bool f() { for (;;) { c.x = c.x + 2.0; if (c.x > v_h.w) { break; } } return v_h.z > 0.5; }
void main() {
    c = vec4(0.25);
    if (v_h.x < 0.5 || f()) { c.y = 1.0; }
    gl_FragColor = c;
}
