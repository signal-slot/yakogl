const mediump mat3 in0 = mat3(1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.2, -0.3, 1.0);
varying mediump vec3 v_coords;

void main (void)
{
    mediump vec3 res = in0 * v_coords;
    gl_FragColor = vec4(res, 1.0);
}
