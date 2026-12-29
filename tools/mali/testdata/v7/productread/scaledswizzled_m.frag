precision mediump float;
varying vec4 v;
uniform vec4 h;
uniform mat4 m;
void main() {
    vec4 t = m * v;
    vec4 q = 0.3 * t.wzyx;
    gl_FragColor = vec4(distance(h, q));
}
