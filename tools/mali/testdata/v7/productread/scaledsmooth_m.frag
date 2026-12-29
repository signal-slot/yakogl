precision mediump float;
varying vec4 v;
uniform vec4 h;
uniform mat4 m;
void main() {
    vec4 t = m * v;
    vec4 q = 0.3 * t;
    gl_FragColor = smoothstep(vec4(0.0), vec4(1.0), q);
}
