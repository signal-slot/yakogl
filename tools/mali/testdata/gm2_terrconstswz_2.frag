precision mediump float;
varying vec4 x;
void main(void)
{
    const vec4 D = vec4(0.0, 0.5, 1.0, 2.0);
    float n_ = 1.0 / 7.0;
    vec3 ns = n_ * D.wyz - D.xzx;
    vec4 j = x - 49.0 * floor(x * ns.z * ns.z);
    gl_FragColor = j * ns.x + ns.yyyy;
}
