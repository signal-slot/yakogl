const highp mat3 in0 = mat3(1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.2, -0.3, 1.0);
varying highp vec3 v_coords;

void main (void)
{
    highp vec3 res = in0 * v_coords;
    gl_FragColor = vec4(res, 1.0);
}
