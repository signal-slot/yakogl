precision mediump float;
varying vec2 a;
uniform mat2 m2;
void main() {
    vec3 w = a.xyx;
    gl_FragColor = vec4(m2 * w.xz, 1.0, 1.0);
}
