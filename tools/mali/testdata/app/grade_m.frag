precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_tex;
uniform vec3 u_lift;
uniform vec3 u_gamma;
uniform vec3 u_gain;
uniform float u_saturation;
uniform mat3 u_mix;
void main() {
    vec3 c = texture2D(u_tex, v_uv).rgb;
    c = u_mix * c;
    c = clamp(c * u_gain + u_lift * (1.0 - c), 0.0, 1.0);
    c = pow(c, 1.0 / u_gamma);
    float l = dot(c, vec3(0.2126, 0.7152, 0.0722));
    gl_FragColor = vec4(mix(vec3(l), c, u_saturation), 1.0);
}
