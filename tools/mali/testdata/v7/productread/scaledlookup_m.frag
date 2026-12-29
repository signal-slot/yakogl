precision mediump float;
varying vec4 v;
uniform vec4 h;
uniform mat4 m;
uniform sampler2D s;
void main() {
    vec4 t = m * v;
    vec4 q = 0.3 * t;
    gl_FragColor = texture2D(s, vec2(v.x, distance(h, q)));
}
