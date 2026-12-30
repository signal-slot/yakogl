precision mediump float;
varying vec2 a;
uniform mat3 m3;
void main() {
    vec2 l = a * 2.0;
    vec3 w = l.xyy;
    gl_FragColor = vec4(m3 * w, 1.0);
}
