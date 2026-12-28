precision mediump float;
varying vec4 v;
uniform sampler2D t;
uniform vec2 d;
uniform float w[5];
void main() {
    vec4 s = vec4(0.0);
    for (int k = 0; k < 9; k++) {
        int i = k < 4 ? 4 - k : k - 4;
        s += texture2D(t, v.xy + d * float(k - 4)) * w[i];
    }
    gl_FragColor = s;
}
