precision mediump float;
varying vec4 v;
uniform sampler2D t;
uniform vec2 d;
uniform int n;
void main() {
    vec4 a = texture2D(t, v.xy + d * float(n - 3));
    vec4 b = texture2D(t, v.zw - d * float(n + 3));
    gl_FragColor = a * b + float(n * 3);
}
