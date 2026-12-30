precision mediump float;
varying vec2 a;
uniform mat3 m3;
void main() {
    vec3 w = a.xyy;
    gl_FragColor = vec4(m3 * w, 1.0);
}
