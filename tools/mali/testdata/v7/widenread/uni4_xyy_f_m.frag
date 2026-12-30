precision mediump float;
varying vec2 a;
uniform mat4 m4;
void main() {
    vec4 w = a.xyyx;
    gl_FragColor = m4 * w;
}
