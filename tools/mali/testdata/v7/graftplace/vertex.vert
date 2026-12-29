attribute vec4 a;
uniform vec4 u;
varying vec4 v;
void main() {
    v = a;
    vec4 t = a * u;
    float x = t.x;
    gl_Position = vec4(x, (t = u).y, 0.0, 1.0);
}
