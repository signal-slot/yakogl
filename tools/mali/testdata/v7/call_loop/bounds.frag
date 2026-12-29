precision mediump float;
varying highp vec4 v_h;
vec4 c;
void f() { while (c.x < v_h.z) { c.x += 0.125; } }
void main() {
    c = vec4(0.25);
    if (v_h.x < 0.5) { c.y = 1.0; }
    f();
    c.x = c.x * 0.5;
    gl_FragColor = c;
}
