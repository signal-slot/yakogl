attribute vec4 a;
uniform vec4 u;
varying vec4 v;
void main() {
    mat2 m = mat2(a.xy, a.zw);
    v = u;
    gl_Position = vec4(m[0], m[1]);
}
