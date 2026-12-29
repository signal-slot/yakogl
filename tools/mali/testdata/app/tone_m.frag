precision mediump float;
varying vec3 v_p; varying vec3 v_n; varying vec2 v_uv;
uniform sampler2D light;
uniform int curve;
uniform float stops;

vec3 shoulder(vec3 x) {
    return clamp(x * (3.0 * x + 0.1) / (x * (2.9 * x + 0.7) + 0.2), 0.0, 1.0);
}

vec3 toe(vec3 x) {
    const float a = 0.25, b = 0.6, c = 0.02;
    return (x * (a * x + b * c)) / (x * (a * x + b) + c) - c / b;
}

void main() {
    vec3 c = texture2D(light, v_uv).rgb * exp2(stops);
    if (curve == 0) c = shoulder(c);
    else if (curve == 1) c = toe(c * 1.5) / toe(vec3(8.0));
    else c = c / (1.0 + dot(c, vec3(0.2126, 0.7152, 0.0722)));
    /* sRGB's curve: linear below 0.0031308 */
    bvec3 low = lessThan(c, vec3(0.0031308));
    gl_FragColor = vec4(mix(1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, c * 12.92, vec3(low)), 1.0);
}
