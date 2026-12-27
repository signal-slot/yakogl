uniform highp mat3 u_in0;
varying highp vec3 v_coords;

void main (void)
{
    highp vec3 res = u_in0 * v_coords;
    gl_FragColor = vec4(res, 1.0);
}
