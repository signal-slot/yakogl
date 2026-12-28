precision mediump float;
varying vec4 v;
uniform float k;
void main() {
    vec2 c = v.xy * 2.0 - 1.0;
    vec2 bent = c * (1.0 + k * dot(c, c));
    vec2 at = bent * 0.5 + 0.5;
    gl_FragColor = vec4(at, at.yx * at);
}
