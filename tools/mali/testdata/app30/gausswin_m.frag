precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_image;
uniform vec2 u_step;
void main() {
    float weight[4];
    weight[0] = 0.2270;
    weight[1] = 0.1946;
    weight[2] = 0.1216;
    weight[3] = 0.0703;
    vec4 sum = texture2D(u_image, v_uv) * weight[0];
    for (int i = 1; i < 4; i++) {
        vec2 off = u_step * float(i);
        sum += texture2D(u_image, v_uv + off) * weight[i];
        sum += texture2D(u_image, v_uv - off) * weight[i];
    }
    gl_FragColor = sum;
}
