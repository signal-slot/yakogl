precision mediump float;
varying vec3 v_p;
varying vec3 v_n;
varying vec2 v_uv;
uniform sampler2D tex;
uniform vec2 dir;
uniform float w[5];
void main() {
    vec3 sum = vec3(0.0);
    for (int k = 0; k < 9; k++) {
        int d = k < 4 ? 4 - k : k - 4;
        sum += texture2D(tex, v_uv + dir * float(k - 4)).rgb * w[d];
    }
    gl_FragColor = vec4(sum, 1.0);
}
