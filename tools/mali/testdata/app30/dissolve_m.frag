precision mediump float;
varying vec3 v_pos;
varying vec3 v_normal;
varying vec2 v_uv;
uniform sampler2D u_albedo;
uniform sampler2D u_noise;
uniform float u_amount;
uniform vec3 u_ember;
void main() {
    float n = texture2D(u_noise, v_uv * 2.0).r;
    float left = n - u_amount;
    if (left < 0.0)
        discard;
    vec3 c = texture2D(u_albedo, v_uv).rgb;
    float burn = 1.0 - smoothstep(0.0, 0.08, left);
    c = mix(c, u_ember * 2.0, burn * step(0.001, u_amount));
    gl_FragColor = vec4(c, 1.0);
}
