varying mediump vec3 v_coords;
uniform mediump mat3 u_in1;

void main (void)
{
    mediump vec3 res = v_coords * u_in1;
    gl_FragColor = vec4(res, 1.0);
}
