precision mediump float;
varying vec4 v;
uniform float e;
uniform sampler2D t;
void main() {
    float m = 1.0;
    if (v.x > e) {
        vec4 c = texture2D(t, v.xy);
        if (c.a < 0.5) discard;
        m = c.r > 0.5 ? 1.0 : 0.0;
    }
    gl_FragColor = v * m;
}
