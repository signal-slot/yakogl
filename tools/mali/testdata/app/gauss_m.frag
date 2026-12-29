precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_tex;
uniform vec2 u_step;
uniform float u_sigma;
const int RADIUS = 6;
void main() {
    vec4 acc = vec4(0.0);
    float total = 0.0;
    for (int i = -RADIUS; i <= RADIUS; i++) {
        float x = float(i);
        float w = exp(-0.5 * x * x / (u_sigma * u_sigma));
        acc += texture2D(u_tex, v_uv + u_step * x) * w;
        total += w;
    }
    gl_FragColor = acc / total;
}
