precision mediump float;
varying highp vec4 v_h;
vec4 c;
float f() { for (;;) { c.x = 3.0 - c.x; break; } return v_h.z; }
void main() {
    c = vec4(0.25);
    c.y = v_h.x < 0.5 ? f() : 1.0;
    gl_FragColor = c;
}
