precision mediump float;
varying vec4 v;
uniform vec4 h;
uniform mat4 m;
void main() {
    vec4 t = m * v;
    vec4 q = vec4(0.1, 0.2, 0.3, 0.4) * t;
    gl_FragColor = vec4(distance(h, q));
}
